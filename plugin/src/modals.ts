// Small modals: text prompt, share settings, versions list.
import { type App, Modal, Notice, Setting } from "obsidian";
import type { Api, HistoryMode, Version } from "./api";

export function prompt(app: App, title: string, label: string, value = ""): Promise<string | null> {
  return new Promise((resolve) => {
    const modal = new (class extends Modal {
      result: string | null = null;
      onOpen() {
        this.titleEl.setText(title);
        let input = value;
        new Setting(this.contentEl).setName(label).addText((t) => {
          t.setValue(value).onChange((v) => (input = v));
          t.inputEl.addEventListener("keydown", (e) => e.key === "Enter" && submit());
          window.setTimeout(() => t.inputEl.focus(), 0);
        });
        const submit = () => {
          this.result = input;
          this.close();
        };
        new Setting(this.contentEl).addButton((b) => b.setButtonText("OK").setCta().onClick(submit));
      }
      onClose() {
        resolve(this.result);
      }
    })(app);
    modal.open();
  });
}

export class ShareSettingsModal extends Modal {
  constructor(
    app: App,
    private api: Api,
    private shareId: number,
    private onSaved: (slug: string) => void,
  ) {
    super(app);
  }

  async onOpen() {
    this.titleEl.setText("Share settings");
    const share = await this.api.getShare(this.shareId);
    let slug = share.slug;
    let history: HistoryMode = share.history_mode;
    new Setting(this.contentEl)
      .setName("Link")
      .setDesc("3–64 characters: letters, digits, - and _.")
      .addText((t) => t.setValue(slug).onChange((v) => (slug = v.trim())));
    new Setting(this.contentEl)
      .setName("Version history for viewers")
      .addDropdown((d) =>
        d
          .addOptions({ none: "Hidden", list: "Versions", diff: "Versions and diffs" })
          .setValue(history)
          .onChange((v) => (history = v as HistoryMode)),
      );
    new Setting(this.contentEl).setName("Encrypted").setDesc(share.encrypted ? "Yes" : "No");
    new Setting(this.contentEl).addButton((b) =>
      b
        .setButtonText("Save")
        .setCta()
        .onClick(async () => {
          try {
            const updated = await this.api.updateShare(this.shareId, { slug, history_mode: history });
            this.onSaved(updated.slug);
            new Notice("Share settings saved");
            this.close();
          } catch (e) {
            new Notice(`Could not save: ${(e as Error).message}`);
          }
        }),
    );
  }
}

export class VersionsModal extends Modal {
  constructor(
    app: App,
    private api: Api,
    private shareId: number,
    private url: (n: number) => string,
  ) {
    super(app);
  }

  async onOpen() {
    this.titleEl.setText("Versions");
    const list = this.contentEl.createDiv({ cls: "note-publish-versions" });
    const versions: Version[] = await this.api.versions(this.shareId);
    if (!versions.length) list.setText("No versions yet.");
    for (const v of versions) {
      const row = list.createDiv({ cls: "note-publish-version" });
      const info = row.createDiv({ cls: "note-publish-version-info" });
      info.createDiv({ text: `v${v.number}${v.message ? ` — ${v.message}` : ""}` });
      info.createDiv({ cls: "note-publish-version-meta", text: new Date(v.created_at * 1000).toLocaleString() });
      new Setting(row)
        .addButton((b) => b.setButtonText("Open").onClick(() => window.open(this.url(v.number))))
        .addButton((b) =>
          b
            .setButtonText("Delete")
            .setWarning()
            .setDisabled(versions.length === 1)
            .onClick(async () => {
              await this.api.deleteVersion(this.shareId, v.number);
              row.remove();
            }),
        );
    }
  }
}
