// 1200×630 Open Graph card built from design system parts: the page on a white canvas with
// a navbar (brand under the BlueLine marker), a badge, the heading, a muted lead and a footer.

export interface OgCard {
  /** Site name, drawn as the navbar brand. */
  site: string;
  /** Optional badge above the title, e.g. the folder or the number of notes. */
  badge?: string;
  title: string;
  description: string;
  /** Host shown in the footer. */
  host: string;
  /** Manrope font file from the design system (`/assets/manrope.woff2`). */
  font?: ArrayBuffer;
}

// Light theme tokens of @cofob2/design-system-css.
const T = {
  canvas: "#ffffff",
  border: "#e4e4e7",
  textStrong: "#18181b",
  textMuted: "#52525b",
  textSubtle: "#71717a",
  accent: "#0369a1",
  accentSoft: "#e0f2fe",
  marker: "#7dd3fc",
};
const W = 1200;
const H = 630;
const PAD = 88;
const TEXT_WIDTH = W - PAD * 2;

async function loadFont(font?: ArrayBuffer): Promise<string> {
  if (!font) return "system-ui, sans-serif";
  try {
    const face = new FontFace("Manrope", font, { weight: "100 1000" });
    document.fonts.add(await face.load());
    return "Manrope, system-ui, sans-serif";
  } catch {
    return "system-ui, sans-serif";
  }
}

function wrap(ctx: CanvasRenderingContext2D, text: string, maxLines: number): string[] {
  if (maxLines < 1) return [];
  const words = text.split(/\s+/).filter(Boolean);
  const lines: string[] = [];
  let line = "";
  let used = 0;
  for (const word of words) {
    const next = line ? `${line} ${word}` : word;
    if (ctx.measureText(next).width <= TEXT_WIDTH || !line) {
      line = next;
      used++;
      continue;
    }
    lines.push(line);
    if (lines.length === maxLines) break;
    line = word;
    used++;
  }
  if (line && lines.length < maxLines) lines.push(line);
  if (used < words.length || ctx.measureText(lines.at(-1) ?? "").width > TEXT_WIDTH) {
    let last = lines.at(-1) ?? "";
    while (last && ctx.measureText(`${last}…`).width > TEXT_WIDTH) last = last.slice(0, -1);
    lines[lines.length - 1] = `${last.trimEnd()}…`;
  }
  return lines;
}

/** `.cf-blue-line` marker: a skewed pill under the right 75% of the text. */
function blueLine(ctx: CanvasRenderingContext2D, x: number, baseline: number, width: number, size: number) {
  const w = width * 0.75;
  const h = size * 0.5;
  ctx.save();
  ctx.translate(x + width + size * 0.25 - w, baseline + size * 0.18 - h);
  ctx.transform(1, Math.tan((-6 * Math.PI) / 180), 0, 1, 0, 0);
  ctx.fillStyle = T.marker;
  ctx.beginPath();
  ctx.roundRect(0, 0, w, h, h / 2);
  ctx.fill();
  ctx.restore();
}

function rule(ctx: CanvasRenderingContext2D, y: number) {
  ctx.fillStyle = T.border;
  ctx.fillRect(0, y, W, 2);
}

export async function ogImage(card: OgCard): Promise<ArrayBuffer> {
  const family = await loadFont(card.font);
  const canvas = document.createElement("canvas");
  canvas.width = W;
  canvas.height = H;
  const ctx = canvas.getContext("2d")!;
  ctx.textBaseline = "alphabetic";
  ctx.fillStyle = T.canvas;
  ctx.fillRect(0, 0, W, H);

  // Navbar: brand with the BlueLine marker.
  ctx.font = `700 28px ${family}`;
  const brand = ctx.measureText(card.site).width;
  blueLine(ctx, PAD, 68, brand, 28);
  ctx.fillStyle = T.textStrong;
  ctx.fillText(card.site, PAD, 68);
  rule(ctx, 112);

  let y = 184;
  if (card.badge) {
    ctx.font = `600 20px ${family}`;
    const label = wrap(ctx, card.badge, 1)[0] ?? "";
    const bw = Math.min(ctx.measureText(label).width + 32, TEXT_WIDTH);
    ctx.fillStyle = T.accentSoft;
    ctx.beginPath();
    ctx.roundRect(PAD, y - 6, bw, 38, 19);
    ctx.fill();
    ctx.fillStyle = T.accent;
    ctx.fillText(label, PAD + 16, y + 20);
    y += 38 + 28;
  }

  const size = card.title.length > 72 ? 40 : card.title.length > 40 ? 46 : 54;
  ctx.fillStyle = T.textStrong;
  ctx.font = `800 ${size}px ${family}`;
  ctx.letterSpacing = `${-size * 0.02}px`;
  for (const line of wrap(ctx, card.title, 3)) {
    y += size;
    ctx.fillText(line, PAD, y);
    y += size * 0.12;
  }
  ctx.letterSpacing = "0px";

  const footer = H - 84;
  ctx.fillStyle = T.textMuted;
  ctx.font = `400 24px ${family}`;
  const lead = 24 * 1.5;
  y += 20;
  for (const line of wrap(ctx, card.description, Math.min(3, Math.floor((footer - 40 - y) / lead)))) {
    y += lead;
    ctx.fillText(line, PAD, y);
  }

  // Footer: rule and host.
  rule(ctx, footer);
  ctx.fillStyle = T.textSubtle;
  ctx.font = `500 20px ${family}`;
  ctx.fillText(card.host, PAD, footer + 50);

  const blob = await new Promise<Blob>((ok, fail) =>
    canvas.toBlob((b) => (b ? ok(b) : fail(new Error("canvas"))), "image/png"),
  );
  return blob.arrayBuffer();
}

/** Plain-text excerpt of a note for the card description. */
export function excerpt(md: string, max = 220): string {
  const body = md.replace(/^---\n[\s\S]*?\n---\n?/, "").replace(/^(```|~~~)[\s\S]*?^\1/gm, "");
  const text = body
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l && !/^(#|!\[|```|\||>\s*\[!|%%)/.test(l))
    .join(" ")
    .replace(/!?\[\[([^\]|]*\|)?([^\]]*)\]\]/g, "$2")
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/[*_=`>~]/g, "")
    .replace(/\s+/g, " ")
    .trim();
  return text.length > max ? `${text.slice(0, max).trimEnd()}…` : text;
}
