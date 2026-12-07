// 1200×630 Open Graph card in the style of cofob.dev social cards (Manrope, sky canvas).

export interface OgCard {
  /** Small accent line above the title, e.g. site name and folder. */
  eyebrow: string;
  title: string;
  description: string;
  /** Bottom line, e.g. the site host. */
  footer: string;
  /** Manrope font file from the design system (`/assets/manrope.woff2`). */
  font?: ArrayBuffer;
}

// Palette of the cofob.dev social card.
const COLORS = { canvas: "#f0f9ff", text: "#27272a", accent: "#0369a1", muted: "#52525b" };
const PAD = 64;
const WIDTH = 1200 - PAD * 2;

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
  const words = text.split(/\s+/).filter(Boolean);
  const lines: string[] = [];
  let line = "";
  let used = 0;
  for (const word of words) {
    const next = line ? `${line} ${word}` : word;
    if (ctx.measureText(next).width <= WIDTH || !line) {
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
  if (used < words.length || ctx.measureText(lines.at(-1) ?? "").width > WIDTH) {
    let last = lines.at(-1) ?? "";
    while (last && ctx.measureText(`${last}…`).width > WIDTH) last = last.slice(0, -1);
    lines[lines.length - 1] = `${last.trimEnd()}…`;
  }
  return lines;
}

export async function ogImage(card: OgCard): Promise<ArrayBuffer> {
  const family = await loadFont(card.font);
  const canvas = document.createElement("canvas");
  canvas.width = 1200;
  canvas.height = 630;
  const ctx = canvas.getContext("2d")!;
  ctx.textBaseline = "top";
  ctx.fillStyle = COLORS.canvas;
  ctx.fillRect(0, 0, 1200, 630);

  let y = PAD;
  ctx.fillStyle = COLORS.accent;
  ctx.font = `700 28px ${family}`;
  ctx.fillText(wrap(ctx, card.eyebrow, 1)[0] ?? "", PAD, y);
  y += 28 + 24;

  const size = card.title.length > 72 ? 54 : card.title.length > 46 ? 64 : 76;
  ctx.fillStyle = COLORS.text;
  ctx.font = `700 ${size}px ${family}`;
  ctx.letterSpacing = "-2px";
  for (const line of wrap(ctx, card.title, 3)) {
    ctx.fillText(line, PAD, y);
    y += size * 1.08;
  }
  ctx.letterSpacing = "0px";
  y += 24;

  ctx.fillStyle = COLORS.muted;
  ctx.font = `400 28px ${family}`;
  const room = Math.max(0, Math.floor((630 - PAD - 30 - 32 - y) / (28 * 1.35)));
  for (const line of wrap(ctx, card.description, Math.min(room, 4))) {
    ctx.fillText(line, PAD, y);
    y += 28 * 1.35;
  }

  ctx.fillStyle = COLORS.text;
  ctx.font = `700 30px ${family}`;
  ctx.fillText(card.footer, PAD, 630 - PAD - 30);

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
