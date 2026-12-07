// Entry point for every page: design system controllers and small page behaviours.
import { initDesignSystem } from "@cofob2/design-system-css";
import { enhanceNote, initDownloads, initEncrypted, keepKeyInLinks, plainFiles } from "./viewer";

const designSystem = initDesignSystem(document);
window.addEventListener("pagehide", () => designSystem.destroy(), { once: true });

// Confirm destructive forms.
document.addEventListener("submit", (e) => {
  const form = e.target as HTMLFormElement;
  const question = form.dataset.confirm;
  if (question && !confirm(question)) e.preventDefault();
});

keepKeyInLinks(document);

// On phones the page list starts collapsed above the note.
if (matchMedia("(max-width: 48rem)").matches) document.querySelector(".np-tree-details")?.removeAttribute("open");

const note = document.getElementById("np-note");
const diff = document.getElementById("np-diff");
if (note?.hasAttribute("data-encrypted") || diff) {
  initEncrypted().catch((err) => {
    console.error(err);
    const target = note ?? diff!;
    target.innerHTML = "";
    const alert = document.createElement("aside");
    alert.className = "cf-alert";
    alert.dataset.tone = "danger";
    alert.textContent = location.hash
      ? "Could not decrypt this note. The link may be incomplete or wrong."
      : "This note is encrypted. Open the full link, including the part after #.";
    target.append(alert);
  });
} else if (note) {
  enhanceNote(note);
  initDownloads(plainFiles(note.dataset.base!), note.dataset.noteId!);
}

const editor = document.getElementById("np-editor");
if (editor) import("./editor").then((m) => m.initEditor(editor as HTMLFormElement));
