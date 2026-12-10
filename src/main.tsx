import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import { LiveAlertPopup } from "./components/LiveAlertPopup";
import "./index.css";

let windowLabel = "main";
try {
  windowLabel = getCurrentWindow().label;
} catch {
  windowLabel = "main";
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {windowLabel === "live-alert" ? <LiveAlertPopup /> : <App />}
  </React.StrictMode>
);
