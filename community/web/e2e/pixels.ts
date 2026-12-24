import type { Page } from "@playwright/test";

/** Độ lệch màu lớn nhất (0–255) giữa chế độ sáng và tối của máy. Làm mịn cạnh có thể lệch 1 dù màu y hệt. */
export async function schemeDifference(page: Page, fullPage = false): Promise<number> {
  const shots: string[] = [];
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme, reducedMotion: "reduce" });
    if (await page.evaluate(() => matchMedia("(prefers-color-scheme: dark)").matches) !== (colorScheme === "dark")) throw new Error("không giả lập được chế độ tối");
    shots.push((await page.screenshot({ fullPage })).toString("base64"));
  }
  return page.evaluate(async (list) => {
    const [a, b] = await Promise.all(list.map(async (s) => {
      const img = await createImageBitmap(new Blob([Uint8Array.from(atob(s), (c) => c.charCodeAt(0))], { type: "image/png" }));
      const ctx = new OffscreenCanvas(img.width, img.height).getContext("2d")!;
      ctx.drawImage(img, 0, 0);
      return ctx.getImageData(0, 0, img.width, img.height).data;
    }));
    if (a!.length !== b!.length) return 255;
    let max = 0;
    for (let i = 0; i < a!.length; i++) max = Math.max(max, Math.abs(a![i]! - b![i]!));
    return max;
  }, shots);
}
