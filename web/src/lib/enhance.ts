// Progressive enhancement of rendered notes: callouts, code blocks, math, diagrams, links.
import { tokenizeBashCommand } from "@cofob2/design-system-css";

/** Math, diagrams, syntax highlighting, foldable callouts and copy buttons. */
export async function enhanceNote(root: HTMLElement) {
  // Links to share files are downloads or raw files, not app pages.
  for (const a of root.querySelectorAll<HTMLAnchorElement>("a[href*='/-/f/'], a[download]")) {
    a.setAttribute("data-sveltekit-reload", "");
  }

  for (const callout of root.querySelectorAll<HTMLElement>(".callout")) {
    const fold = callout.dataset.calloutFold;
    if (fold === "none" || !fold) continue;
    callout.dataset.collapsed = String(fold === "collapsed");
    const title = callout.querySelector<HTMLElement>(".callout-title");
    title?.setAttribute("role", "button");
    title?.setAttribute("tabindex", "0");
    const toggle = () => (callout.dataset.collapsed = String(callout.dataset.collapsed !== "true"));
    title?.addEventListener("click", toggle);
    title?.addEventListener("keydown", (e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), toggle()));
  }

  for (const pre of root.querySelectorAll<HTMLPreElement>("pre:not(.diff)")) {
    const code = pre.querySelector("code");
    if (!code || code.classList.contains("language-mermaid")) continue;
    // Same markup as the design system CodeBlock: toolbar with language and copy button.
    const language = [...code.classList].find((c) => c.startsWith("language-"))?.slice(9) ?? "";
    code.setAttribute("data-cf-copy-source", "");
    pre.classList.add("cf-code-block__pre");
    pre.tabIndex = 0;
    const wrap = document.createElement("div");
    wrap.className = "cf-code-block";
    wrap.setAttribute("data-cf-copy-scope", "");
    if (language) wrap.dataset.language = language;
    wrap.innerHTML = `<div class="cf-code-block__toolbar"><span class="cf-code-block__language"></span><button type="button" class="cf-code-copy" data-cf-copy-button><span data-cf-copy-label>Copy</span></button></div>`;
    wrap.querySelector(".cf-code-block__language")!.textContent = language;
    pre.replaceWith(wrap);
    wrap.append(pre);
  }

  const math = root.querySelectorAll<HTMLElement>("[data-math-style]");
  if (math.length) {
    const { default: katex } = await import("katex");
    for (const el of math) {
      katex.render(el.textContent ?? "", el, {
        displayMode: el.dataset.mathStyle === "display",
        output: "mathml",
        throwOnError: false,
      });
    }
  }

  const diagrams = root.querySelectorAll<HTMLElement>("code.language-mermaid");
  if (diagrams.length) {
    const { default: mermaid } = await import("mermaid");
    const dark = document.documentElement.dataset.theme === "dark";
    mermaid.initialize({ startOnLoad: false, securityLevel: "strict", theme: dark ? "dark" : "default" });
    const nodes = [...diagrams].map((code) => {
      const div = document.createElement("div");
      div.className = "mermaid";
      div.textContent = code.textContent;
      code.closest("pre")!.replaceWith(div);
      return div;
    });
    await mermaid.run({ nodes });
  }

  await highlight(root);
}

const SHELL = new Set(["bash", "sh", "shell", "zsh", "fish", "console", "terminal", "shellscript"]);

/**
 * Syntax highlighting in the design system palette. Shell code uses the design system Bash
 * tokenizer (`.cf-syntax-token`); other languages use highlight.js, auto-detected when the
 * block has no language.
 */
async function highlight(root: HTMLElement) {
  const blocks = [...root.querySelectorAll<HTMLElement>(".cf-code-block code")];
  const rest: HTMLElement[] = [];
  for (const code of blocks) {
    const language = [...code.classList].find((c) => c.startsWith("language-"))?.slice(9);
    if (!language || !SHELL.has(language)) {
      rest.push(code);
      continue;
    }
    code.replaceChildren(
      ...tokenizeBashCommand(code.textContent ?? "").map((t) => {
        if (t.kind === "plain") return document.createTextNode(t.value);
        const span = document.createElement("span");
        span.className = "cf-syntax-token";
        span.dataset.token = t.kind;
        span.textContent = t.value;
        return span;
      }),
    );
  }
  if (!rest.length) return;
  const { default: hljs } = await import("highlight.js/lib/common");
  for (const code of rest) {
    const language = [...code.classList].find((c) => c.startsWith("language-"))?.slice(9);
    if (language && hljs.getLanguage(language)) {
      hljs.highlightElement(code);
    } else if (!language) {
      const result = hljs.highlightAuto(code.textContent ?? "");
      if (result.relevance >= 7) code.innerHTML = result.value;
    }
  }
}

