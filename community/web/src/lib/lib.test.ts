import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useDraft } from "./draft";
import { relativeTime } from "./time";

describe("relativeTime", () => {
  const now = Date.parse("2026-03-10T12:00:00Z");
  it.each([
    ["2026-03-10T11:59:40Z", "vừa xong"],
    ["2026-03-10T11:57:00Z", "3 phút trước"],
    ["2026-03-10T09:00:00Z", "3 giờ trước"],
    ["2026-03-07T12:00:00Z", "3 ngày trước"],
    ["2025-12-10T12:00:00Z", "3 tháng trước"],
    ["2023-03-10T12:00:00Z", "3 năm trước"],
    ["2026-03-10T12:05:00Z", "vừa xong"], // đồng hồ lệch: không bao giờ ra "âm"
    ["không phải ngày", ""],
  ])("%s ⇒ %s", (iso, want) => expect(relativeTime(iso, now)).toBe(want));
});

describe("useDraft", () => {
  afterEach(() => { localStorage.clear(); vi.useRealTimers(); });
  it("khôi phục bản nháp đã lưu, lưu sau khi ngừng gõ, xóa khi clear", () => {
    vi.useFakeTimers();
    localStorage.setItem("k", "nháp cũ có dấu: ệ ữ ặ");
    const { result } = renderHook(() => useDraft("k"));
    expect(result.current.value).toBe("nháp cũ có dấu: ệ ữ ặ");
    act(() => result.current.set("mới"));
    expect(localStorage.getItem("k")).toBe("nháp cũ có dấu: ệ ữ ặ"); // chưa debounce xong
    act(() => { vi.advanceTimersByTime(700); });
    expect(localStorage.getItem("k")).toBe("mới");
    expect(result.current.savedAt).not.toBeNull();
    act(() => result.current.clear());
    expect(localStorage.getItem("k")).toBeNull();
    expect(result.current.value).toBe("");
  });
  it("storage lỗi không làm hỏng trang", () => {
    vi.useFakeTimers();
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("full"); });
    const { result } = renderHook(() => useDraft("x"));
    act(() => result.current.set("abc"));
    expect(() => act(() => { vi.advanceTimersByTime(700); })).not.toThrow();
    expect(result.current.value).toBe("abc");
    vi.restoreAllMocks();
  });
});
