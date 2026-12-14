import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ErrorBoundary } from "../ErrorBoundary";

function Boom(): never {
  throw new Error("Test render failure");
}

describe("ErrorBoundary", () => {
  it("renders fallback recovery UI when child throws", () => {
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    render(
      <ErrorBoundary>
        <Boom />
      </ErrorBoundary>
    );
    expect(screen.getByText("Giao diện gặp sự cố bất ngờ")).toBeTruthy();
    expect(screen.getByText("Test render failure")).toBeTruthy();
    expect(screen.getByRole("button", { name: /Tải lại giao diện/i })).toBeTruthy();
    spy.mockRestore();
  });
});
