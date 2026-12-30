import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  test: {
    environment: "jsdom",
    pool: "vmThreads",
    globals: true,
    testTimeout: 15000,
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
