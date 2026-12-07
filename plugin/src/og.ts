// 1200×630 Open Graph card drawn with canvas.

function wrap(ctx: CanvasRenderingContext2D, text: string, width: number, maxLines: number): string[] {
  const words = text.split(/\s+/);
  const lines: string[] = [];
  let line = "";
  for (const word of words) {
    const next = line ? `${line} ${word}` : word;
    if (ctx.measureText(next).width > width && line) {
      lines.push(line);
      line = word;
      if (lines.length === maxLines) break;
    } else {
      line = next;
    }
  }
  if (lines.length < maxLines && line) lines.push(line);
  if (lines.length === maxLines && words.join(" ") !== lines.join(" ")) {
    lines[maxLines - 1] = lines[maxLines - 1].replace(/\s*\S*$/, "…");
  }
  return lines;
}

export async function ogImage(title: string, subtitle: string, site: string): Promise<ArrayBuffer> {
  const canvas = document.createElement("canvas");
  canvas.width = 1200;
  canvas.height = 630;
  const ctx = canvas.getContext("2d")!;
  const font = "Manrope, Inter, system-ui, sans-serif";

  ctx.fillStyle = "#f7f8fb";
  ctx.fillRect(0, 0, 1200, 630);
  ctx.fillStyle = "#2f6bff";
  ctx.fillRect(0, 0, 16, 630);

  ctx.fillStyle = "#5b6477";
  ctx.font = `600 32px ${font}`;
  ctx.fillText(site, 80, 110);

  ctx.fillStyle = "#11151f";
  ctx.font = `800 72px ${font}`;
  wrap(ctx, title, 1040, 3).forEach((line, i) => ctx.fillText(line, 80, 240 + i * 88));

  ctx.fillStyle = "#5b6477";
  ctx.font = `500 34px ${font}`;
  wrap(ctx, subtitle, 1040, 2).forEach((line, i) => ctx.fillText(line, 80, 540 + i * 44));

  const blob = await new Promise<Blob>((ok, fail) =>
    canvas.toBlob((b) => (b ? ok(b) : fail(new Error("canvas"))), "image/png"),
  );
  return blob.arrayBuffer();
}
