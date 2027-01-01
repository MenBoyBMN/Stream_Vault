use crate::models::SystemPerfMetrics;
use std::time::{Duration, Instant};
use sysinfo::{Networks, System};

const CACHE_TTL: Duration = Duration::from_millis(1500);
const DEFAULT_LINK_SPEED_BPS: u64 = 1_000_000_000; // 1 Gbps fallback

#[cfg(windows)]
mod pdh {
    use std::ffi::c_void;
    use std::ptr;

    type PdhHQuery = *mut c_void;
    type PdhHCounter = *mut c_void;
    type PdhStatus = u32;

    const ERROR_SUCCESS: PdhStatus = 0;
    const PDH_MORE_DATA: PdhStatus = 0x8000_07D2;
    const PDH_FMT_DOUBLE: u32 = 0x0000_0200;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PdhFmtCounterValue {
        c_status: u32,
        double_value: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PdhFmtCounterValueItemW {
        sz_name: *const u16,
        fmt_value: PdhFmtCounterValue,
    }

    #[link(name = "pdh")]
    extern "system" {
        fn PdhOpenQueryW(
            sz_data_source: *const u16,
            dw_user_data: usize,
            ph_query: *mut PdhHQuery,
        ) -> PdhStatus;
        fn PdhAddEnglishCounterW(
            h_query: PdhHQuery,
            sz_full_counter_path: *const u16,
            dw_user_data: usize,
            ph_counter: *mut PdhHCounter,
        ) -> PdhStatus;
        fn PdhCollectQueryData(h_query: PdhHQuery) -> PdhStatus;
        fn PdhGetFormattedCounterValue(
            h_counter: PdhHCounter,
            dw_format: u32,
            lpdw_type: *mut u32,
            p_value: *mut PdhFmtCounterValue,
        ) -> PdhStatus;
        fn PdhGetFormattedCounterArrayW(
            h_counter: PdhHCounter,
            dw_format: u32,
            lpdw_buffer_size: *mut u32,
            lpdw_item_count: *mut u32,
            item_buffer: *mut PdhFmtCounterValueItemW,
        ) -> PdhStatus;
        fn PdhCloseQuery(h_query: PdhHQuery) -> PdhStatus;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn wide_ptr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while len < 512 && *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        String::from_utf16_lossy(slice)
    }

    fn read_counter_array(counter: PdhHCounter) -> Option<Vec<(String, f64)>> {
        if counter.is_null() {
            return None;
        }
        let mut buf_size: u32 = 0;
        let mut item_count: u32 = 0;
        let mut status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                ptr::null_mut(),
            )
        };
        if status != PDH_MORE_DATA || buf_size == 0 {
            return None;
        }
        let mut aligned_buf: Vec<u64>;
        let mut items_ptr: *mut PdhFmtCounterValueItemW;
        let mut attempts = 0;
        loop {
            let align = std::mem::align_of::<PdhFmtCounterValueItemW>();
            let cap = (buf_size as usize).div_ceil(align);
            aligned_buf = vec![0u64; cap.max(1)];
            items_ptr = aligned_buf.as_mut_ptr() as *mut PdhFmtCounterValueItemW;
            status = unsafe {
                PdhGetFormattedCounterArrayW(
                    counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    items_ptr,
                )
            };
            if status == PDH_MORE_DATA && attempts < 1 && buf_size > 0 {
                attempts += 1;
                continue;
            }
            break;
        }
        if status != ERROR_SUCCESS || item_count == 0 {
            return None;
        }
        let mut out = Vec::with_capacity(item_count as usize);
        for i in 0..(item_count as usize) {
            let item = unsafe { *items_ptr.add(i) };
            if item.fmt_value.c_status != ERROR_SUCCESS {
                continue;
            }
            let name = unsafe { wide_ptr_to_string(item.sz_name) };
            let val = item.fmt_value.double_value;
            if val.is_finite() && val >= 0.0 {
                out.push((name, val));
            }
        }
        Some(out)
    }

    fn read_counter_scalar(counter: PdhHCounter) -> Option<f64> {
        if counter.is_null() {
            return None;
        }
        let mut val = PdhFmtCounterValue {
            c_status: 0,
            double_value: 0.0,
        };
        let status =
            unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, ptr::null_mut(), &mut val) };
        if status == ERROR_SUCCESS
            && val.c_status == ERROR_SUCCESS
            && val.double_value.is_finite()
            && val.double_value >= 0.0
        {
            Some(val.double_value)
        } else {
            None
        }
    }

    pub struct PdhSample {
        pub gpu_percent: Option<f32>,
        pub disk_percent: Option<f32>,
        pub logical_disks: Vec<(String, f64)>,
        pub net_link_bps: u64,
    }

    pub struct PdhSampler {
        query: PdhHQuery,
        gpu_counter: PdhHCounter,
        disk_counter: PdhHCounter,
        logical_disk_counter: PdhHCounter,
        net_bw_counter: PdhHCounter,
    }

    // SAFETY: PDH query and counter handles are only accessed behind a Mutex inside SystemPerfSampler.
    unsafe impl Send for PdhSampler {}

    impl Drop for PdhSampler {
        fn drop(&mut self) {
            if !self.query.is_null() {
                unsafe {
                    let _ = PdhCloseQuery(self.query);
                }
                self.query = ptr::null_mut();
            }
        }
    }

    impl PdhSampler {
        pub fn new() -> Option<Self> {
            let mut query: PdhHQuery = ptr::null_mut();
            let open_status = unsafe { PdhOpenQueryW(ptr::null(), 0, &mut query) };
            if open_status != ERROR_SUCCESS || query.is_null() {
                return None;
            }

            let mut gpu_counter: PdhHCounter = ptr::null_mut();
            let gpu_path = to_wide(r"\GPU Engine(*)\Utilization Percentage");
            let gpu_ok = unsafe {
                PdhAddEnglishCounterW(query, gpu_path.as_ptr(), 0, &mut gpu_counter)
                    == ERROR_SUCCESS
            };
            if !gpu_ok {
                gpu_counter = ptr::null_mut();
            }

            let mut disk_counter: PdhHCounter = ptr::null_mut();
            let disk_path = to_wide(r"\PhysicalDisk(_Total)\% Disk Time");
            let disk_ok = unsafe {
                PdhAddEnglishCounterW(query, disk_path.as_ptr(), 0, &mut disk_counter)
                    == ERROR_SUCCESS
            };
            if !disk_ok {
                disk_counter = ptr::null_mut();
            }

            let mut logical_disk_counter: PdhHCounter = ptr::null_mut();
            let logical_disk_path = to_wide(r"\LogicalDisk(*)\% Disk Time");
            let logical_disk_ok = unsafe {
                PdhAddEnglishCounterW(
                    query,
                    logical_disk_path.as_ptr(),
                    0,
                    &mut logical_disk_counter,
                ) == ERROR_SUCCESS
            };
            if !logical_disk_ok {
                logical_disk_counter = ptr::null_mut();
            }

            let mut net_bw_counter: PdhHCounter = ptr::null_mut();
            let net_path = to_wide(r"\Network Interface(*)\Current Bandwidth");
            let net_ok = unsafe {
                PdhAddEnglishCounterW(query, net_path.as_ptr(), 0, &mut net_bw_counter)
                    == ERROR_SUCCESS
            };
            if !net_ok {
                net_bw_counter = ptr::null_mut();
            }

            // Warm up rate-based counters.
            unsafe {
                let _ = PdhCollectQueryData(query);
            }

            Some(Self {
                query,
                gpu_counter,
                disk_counter,
                logical_disk_counter,
                net_bw_counter,
            })
        }

        pub fn sample(&mut self) -> PdhSample {
            let status = unsafe { PdhCollectQueryData(self.query) };
            if status != ERROR_SUCCESS {
                return PdhSample {
                    gpu_percent: None,
                    disk_percent: None,
                    logical_disks: Vec::new(),
                    net_link_bps: 0,
                };
            }

            let gpu_percent = read_counter_array(self.gpu_counter)
                .and_then(|items| super::aggregate_gpu_engine_utilization(&items));

            let disk_percent = read_counter_scalar(self.disk_counter)
                .map(|v| v.clamp(0.0, 100.0) as f32);

            let logical_disks = read_counter_array(self.logical_disk_counter).unwrap_or_default();

            let net_link_bps = read_counter_array(self.net_bw_counter)
                .map(|items| {
                    items
                        .into_iter()
                        .filter(|(name, bw)| {
                            let lower = name.to_ascii_lowercase();
                            *bw > 0.0
                                && !lower.contains("loopback")
                                && !lower.contains("isatap")
                                && !lower.contains("teredo")
                                && !lower.contains("vethernet")
                                && !lower.contains("wsl")
                                && !lower.contains("hyper-v")
                                && !lower.contains("virtual")
                                && !lower.contains("vmware")
                                && !lower.contains("virtualbox")
                                && !lower.contains("vpn")
                                && !lower.contains("tap")
                                && !lower.contains("tun")
                                && !lower.contains("bluetooth")
                                && !lower.contains("npcap")
                        })
                        .map(|(_, bw)| bw as u64)
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0);

            PdhSample {
                gpu_percent,
                disk_percent,
                logical_disks,
                net_link_bps,
            }
        }
    }
}

/// Groups GPU Engine utilization samples by `engtype_*` (e.g. `3D`, `VideoDecode`, `VideoEncode`),
/// sums utilization within each engine type, and returns the max engine utilization clamped to 0..=100%.
/// This mirrors Windows Task Manager's GPU usage calculation across AMD, NVIDIA, and Intel adapters.
pub fn aggregate_gpu_engine_utilization(items: &[(String, f64)]) -> Option<f32> {
    use std::collections::HashMap;
    if items.is_empty() {
        return None;
    }
    // Group by (adapter_luid, engtype) so dual-GPU laptops do not sum iGPU + dGPU together.
    let mut by_adapter_engine: HashMap<(String, String), f64> = HashMap::new();
    for (name, val) in items {
        if !val.is_finite() || *val < 0.0 {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let adapter_key = if let Some(idx) = lower.find("luid_") {
            let rest = &lower[idx + "luid_".len()..];
            let end = rest
                .find("_phys_")
                .or_else(|| rest.find("_eng_"))
                .unwrap_or(rest.len());
            rest[..end].to_string()
        } else {
            "default_gpu".to_string()
        };
        let engine_key = if let Some(idx) = lower.find("engtype_") {
            let rest = &lower[idx + "engtype_".len()..];
            let end = rest
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .unwrap_or(rest.len());
            rest[..end].to_string()
        } else {
            "default".to_string()
        };
        *by_adapter_engine
            .entry((adapter_key, engine_key))
            .or_insert(0.0) += *val;
    }
    let max_val = by_adapter_engine
        .into_values()
        .fold(None::<f64>, |acc, v| Some(acc.map_or(v, |m| m.max(v))))?;
    Some(max_val.clamp(0.0, 100.0) as f32)
}

pub fn extract_windows_drive_letter(path: &str) -> Option<String> {
    let mut s = path.trim();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        s = stripped;
    }
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some(format!("{}:", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

pub fn match_drive_disk_percent(samples: &[(String, f64)], drive_label: Option<&str>) -> Option<f32> {
    let target = drive_label?;
    samples
        .iter()
        .find(|(name, _)| name.trim().eq_ignore_ascii_case(target))
        .map(|(_, val)| val.clamp(0.0, 100.0) as f32)
}

pub fn compute_net_percent(rx_bps: u64, tx_bps: u64, link_bps: u64) -> f32 {
    let effective_link = if link_bps > 0 {
        link_bps
    } else {
        DEFAULT_LINK_SPEED_BPS
    };
    let bits_per_sec = rx_bps.saturating_add(tx_bps).saturating_mul(8);
    ((bits_per_sec as f64 / effective_link as f64) * 100.0).clamp(0.0, 100.0) as f32
}

pub struct SystemPerfSampler {
    sys: System,
    networks: Networks,
    #[cfg(windows)]
    pdh: Option<pdh::PdhSampler>,
    last_sample_at: Option<Instant>,
    last_net_list_refresh: Instant,
    last_metrics: Option<SystemPerfMetrics>,
    last_context_key: Option<(Option<String>, Option<String>, u32)>,
}

impl Default for SystemPerfSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemPerfSampler {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let networks = Networks::new_with_refreshed_list();
        #[cfg(windows)]
        let pdh = pdh::PdhSampler::new();
        Self {
            sys,
            networks,
            #[cfg(windows)]
            pdh,
            last_sample_at: None,
            last_net_list_refresh: Instant::now(),
            last_metrics: None,
            last_context_key: None,
        }
    }

    pub fn sample_with_context(
        &mut self,
        save_dir: &str,
        scratch_dir: Option<&str>,
        internet_speed_mbps: u32,
    ) -> SystemPerfMetrics {
        let save_drive_label = extract_windows_drive_letter(save_dir);
        let scratch_drive_label = scratch_dir
            .and_then(extract_windows_drive_letter)
            .filter(|lbl| save_drive_label.as_deref() != Some(lbl.as_str()));
        let context_key = (
            save_drive_label.clone(),
            scratch_drive_label.clone(),
            internet_speed_mbps,
        );

        let now = Instant::now();
        if let (Some(ts), Some(cached)) = (self.last_sample_at, self.last_metrics.clone()) {
            if now.duration_since(ts) < CACHE_TTL && self.last_context_key.as_ref() == Some(&context_key) {
                return cached;
            }
        }

        let elapsed_secs = self
            .last_sample_at
            .map(|ts| now.duration_since(ts).as_secs_f64())
            .unwrap_or(0.0);

        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        let refresh_list = now.duration_since(self.last_net_list_refresh) >= Duration::from_secs(30);
        self.networks.refresh(refresh_list);
        if refresh_list {
            self.last_net_list_refresh = now;
        }

        let cpu_percent = self.sys.global_cpu_usage().clamp(0.0, 100.0);
        let ram_total_bytes = self.sys.total_memory();
        let ram_used_bytes = self.sys.used_memory();
        let ram_percent = if ram_total_bytes > 0 {
            ((ram_used_bytes as f64 / ram_total_bytes as f64) * 100.0).clamp(0.0, 100.0) as f32
        } else {
            0.0
        };

        let (net_rx_bps, net_tx_bps) = if elapsed_secs > 0.05 {
            let mut rx_total: u64 = 0;
            let mut tx_total: u64 = 0;
            for (iface_name, data) in &self.networks {
                let lower = iface_name.to_ascii_lowercase();
                if lower.contains("loopback") {
                    continue;
                }
                rx_total = rx_total.saturating_add(data.received());
                tx_total = tx_total.saturating_add(data.transmitted());
            }
            (
                (rx_total as f64 / elapsed_secs) as u64,
                (tx_total as f64 / elapsed_secs) as u64,
            )
        } else {
            (0, 0)
        };

        #[cfg(windows)]
        let (gpu_percent, fallback_disk_percent, logical_disks, raw_link_bps) =
            match self.pdh.as_mut() {
                Some(sampler) => {
                    let s = sampler.sample();
                    (s.gpu_percent, s.disk_percent, s.logical_disks, s.net_link_bps)
                }
                None => (None, None, Vec::new(), 0),
            };
        #[cfg(not(windows))]
        let (gpu_percent, fallback_disk_percent, logical_disks, raw_link_bps) =
            (None, None, Vec::<(String, f64)>::new(), 0u64);

        let save_disk_percent =
            match_drive_disk_percent(&logical_disks, save_drive_label.as_deref());
        let scratch_disk_percent =
            match_drive_disk_percent(&logical_disks, scratch_drive_label.as_deref());
        let disk_percent = match (save_disk_percent, scratch_disk_percent) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => fallback_disk_percent,
        };

        let net_link_bps = if raw_link_bps > 0 {
            raw_link_bps
        } else {
            DEFAULT_LINK_SPEED_BPS
        };
        let net_cap_mbps = if internet_speed_mbps > 0 {
            Some(internet_speed_mbps)
        } else {
            None
        };
        let effective_cap_bps = if internet_speed_mbps > 0 {
            (internet_speed_mbps as u64).saturating_mul(1_000_000)
        } else {
            net_link_bps
        };
        let net_percent = compute_net_percent(net_rx_bps, net_tx_bps, effective_cap_bps);

        let metrics = SystemPerfMetrics {
            cpu_percent,
            gpu_percent,
            disk_percent,
            save_disk_percent,
            scratch_disk_percent,
            save_drive_label,
            scratch_drive_label,
            net_percent,
            net_cap_mbps,
            net_rx_bps,
            net_tx_bps,
            net_link_bps,
            ram_percent,
            ram_used_bytes,
            ram_total_bytes,
        };
        self.last_sample_at = Some(now);
        self.last_metrics = Some(metrics.clone());
        self.last_context_key = Some(context_key);
        metrics
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_gpu_engines_by_type_and_clamps() {
        let samples = vec![
            (
                "pid_100_luid_0x0_phys_0_eng_0_engtype_3D".to_string(),
                22.5,
            ),
            (
                "pid_200_luid_0x0_phys_0_eng_0_engtype_3D".to_string(),
                18.0,
            ),
            (
                "pid_300_luid_0x0_phys_0_eng_1_engtype_VideoEncode".to_string(),
                65.0,
            ),
            (
                "pid_400_luid_0x0_phys_0_eng_1_engtype_VideoEncode".to_string(),
                50.0,
            ),
        ];
        // 3D sum = 40.5, VideoEncode sum = 115.0 -> clamped to 100.0
        assert_eq!(aggregate_gpu_engine_utilization(&samples), Some(100.0));

        let moderate = vec![
            ("pid_1_engtype_3D".to_string(), 12.0),
            ("pid_2_engtype_3D".to_string(), 8.5),
            ("pid_3_engtype_VideoDecode".to_string(), 31.2),
        ];
        let val = aggregate_gpu_engine_utilization(&moderate).unwrap();
        assert!((val - 31.2).abs() < 0.01);
        assert_eq!(aggregate_gpu_engine_utilization(&[]), None);
    }

    #[test]
    fn computes_network_percent_with_fallback_and_clamping() {
        // 12.5 MB/s total = 100 Mbps -> 10% of 1 Gbps
        let pct = compute_net_percent(10_000_000, 2_500_000, 1_000_000_000);
        assert!((pct - 10.0).abs() < 0.01);

        // Fallback link speed = 1 Gbps when link_bps is 0
        let pct_fb = compute_net_percent(12_500_000, 0, 0);
        assert!((pct_fb - 10.0).abs() < 0.01);

        // Clamp above 100%
        assert_eq!(compute_net_percent(500_000_000, 500_000_000, 1_000_000_000), 100.0);

        // Custom ISP cap: 150 Mbps = 18.75 MB/s -> 50% at 9.375 MB/s
        let isp_pct = compute_net_percent(9_375_000, 0, 150 * 1_000_000);
        assert!((isp_pct - 50.0).abs() < 0.05);
    }

    #[test]
    fn extracts_drive_letter_and_matches_logical_disk() {
        assert_eq!(
            extract_windows_drive_letter(r"D:\StreamVault_Videos"),
            Some("D:".to_string())
        );
        assert_eq!(
            extract_windows_drive_letter(r"\\?\e:\scratch"),
            Some("E:".to_string())
        );
        assert_eq!(extract_windows_drive_letter("/tmp/videos"), None);

        let disks = vec![
            ("C:".to_string(), 14.0),
            ("d:".to_string(), 92.5),
            ("E:".to_string(), 38.0),
            ("_Total".to_string(), 48.0),
        ];
        assert_eq!(match_drive_disk_percent(&disks, Some("D:")), Some(92.5));
        assert_eq!(match_drive_disk_percent(&disks, Some("E:")), Some(38.0));
        assert_eq!(match_drive_disk_percent(&disks, Some("F:")), None);
        assert_eq!(match_drive_disk_percent(&disks, None), None);
    }
}
