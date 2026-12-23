const KEY = "chat:last";
/** Cộng đồng mở trò chuyện gần nhất trên trình duyệt này. */
export const lastChat = {
  get: (): string | null => { try { return localStorage.getItem(KEY); } catch { return null; } },
  set: (id: string) => { try { localStorage.setItem(KEY, id); } catch { /* bỏ qua */ } },
};
