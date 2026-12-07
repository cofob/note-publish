// Obsidian plugin: publish notes and folders to a note-publish server.
import {
  type App,
  Menu,
  Notice,
  Plugin,
  PluginSettingTab,
  Setting,
  TAbstractFile,
  TFile,
  TFolder,
} from "obsidian";
import { Api, type HistoryMode } from "./api";
import { isDrawing } from "./collect";
import { prompt, ShareSettingsModal, VersionsModal } from "./modals";
import { publish, shareUrl, type ShareState } from "./publish";

interface Settings {
  server: string;
  token: string;
  user: string;
  encryptByDefault: boolean;
  historyMode: HistoryMode;
  ignore: string;
  writeFrontmatter: boolean;
  /** Brand on generated preview images. */
  ogBrand: string;
  /** Vault path → share. */
  shares: Record<string, ShareState>;
}

const DEFAULTS: Settings = {
  server: "https://note.cofob.dev",
  token: "",
  user: "",
  encryptByDefault: false,
  historyMode: "none",
  ignore: "",
  writeFrontmatter: true,
  ogBrand: "cfb shr",
  shares: {},
};

export default class NotePublish extends Plugin {
  prefs!: Settings;
  private loginState = "";

  async onload() {
    this.prefs = { ...DEFAULTS, ...(await this.loadData()) };
    this.addSettingTab(new SettingsTab(this.app, this));

    this.registerObsidianProtocolHandler("note-publish", async (params) => {
      if (!this.loginState || params.state !== this.loginState) {
        new Notice("Note Publish: unexpected login response, try again");
        return;
      }
      this.loginState = "";
      this.prefs.token = params.token;
      if (params.server) this.prefs.server = params.server;
      await this.checkLogin();
    });

    const active = (check: boolean, run: (f: TFile) => unknown) => {
      const file = this.app.workspace.getActiveFile();
      if (!file || !(file.extension === "md" || isDrawing(this.app, file))) return false;
      if (!check) run(file);
      return true;
    };
    this.addCommand({
      id: "publish-note",
      name: "Publish current note",
      checkCallback: (c) => active(c, (f) => this.publish(f)),
    });
    this.addCommand({
      id: "publish-note-message",
      name: "Publish current note with message…",
      checkCallback: (c) => active(c, (f) => this.publish(f, true)),
    });
    this.addCommand({
      id: "publish-folder",
      name: "Publish folder of current note",
      checkCallback: (c) => active(c, (f) => f.parent && this.publish(f.parent)),
    });
    this.addCommand({
      id: "copy-link",
      name: "Copy share link of current note",
      checkCallback: (c) => active(c, (f) => this.copyLink(f)),
    });

    this.registerEvent(this.app.workspace.on("file-menu", (menu, file) => this.fileMenu(menu, file)));
    this.registerEvent(
      this.app.vault.on("rename", async (file, oldPath) => {
        const s = this.prefs.shares[oldPath];
        if (!s) return;
        delete this.prefs.shares[oldPath];
        this.prefs.shares[file.path] = s;
        await this.saveSettings();
      }),
    );
  }

  async saveSettings() {
    await this.saveData(this.prefs);
  }

  api() {
    if (!this.prefs.token) throw new Error("Log in first (Settings → Note Publish)");
    return new Api(this.prefs.server.replace(/\/+$/, ""), this.prefs.token);
  }

  login() {
    this.loginState = crypto.randomUUID();
    window.open(`${this.prefs.server}/auth/plugin?state=${encodeURIComponent(this.loginState)}`);
  }

  async checkLogin() {
    try {
      const me = await this.api().me();
      this.prefs.user = me.name;
      new Notice(`Note Publish: logged in as ${me.name}`);
    } catch (e) {
      this.prefs.user = "";
      new Notice(`Note Publish: login failed: ${(e as Error).message}`);
    }
    await this.saveSettings();
  }

  private fileMenu(menu: Menu, file: TAbstractFile) {
    const publishable = file instanceof TFile && (file.extension === "md" || isDrawing(this.app, file));
    if (!(file instanceof TFolder) && !publishable) return;
    const state = this.prefs.shares[file.path];
    menu.addItem((i) =>
      i
        .setTitle(state ? "Publish new version" : file instanceof TFolder ? "Publish folder" : "Publish note")
        .setIcon("upload-cloud")
        .onClick(() => this.publish(file as TFile | TFolder)),
    );
    if (!state) return;
    menu.addItem((i) => i.setTitle("Copy share link").setIcon("link").onClick(() => this.copyLink(file)));
    menu.addItem((i) =>
      i
        .setTitle("Share settings…")
        .setIcon("settings")
        .onClick(() =>
          new ShareSettingsModal(this.app, this.api(), state.id, async (slug) => {
            state.slug = slug;
            await this.saveSettings();
            await this.writeFrontmatter(file, state);
          }).open(),
        ),
    );
    menu.addItem((i) =>
      i
        .setTitle("Share versions…")
        .setIcon("history")
        .onClick(() => {
          const base = `${this.prefs.server}/s/${state.slug}`;
          const key = state.secret ? `#${state.secret}` : "";
          new VersionsModal(this.app, this.api(), state.id, (n) => `${base}/-/v/${n}${key}`).open();
        }),
    );
    menu.addItem((i) => i.setTitle("Unpublish").setIcon("trash").onClick(() => this.unpublish(file)));
  }

  async publish(root: TFile | TFolder, askMessage = false) {
    const existing = this.prefs.shares[root.path];
    const message = askMessage ? await prompt(this.app, "Publish", "Version message") : undefined;
    if (message === null) return;
    const notice = new Notice("Publishing…", 0);
    try {
      const state = await publish(
        this.app,
        this.api(),
        root,
        existing,
        {
          encrypted: this.prefs.encryptByDefault,
          historyMode: this.prefs.historyMode,
          ignore: this.prefs.ignore,
          message: message || undefined,
          ogBrand: this.prefs.ogBrand,
          server: this.prefs.server.replace(/\/+$/, ""),
        },
        (text) => notice.setMessage(text),
      );
      this.prefs.shares[root.path] = state;
      await this.saveSettings();
      await this.writeFrontmatter(root, state);
      const url = shareUrl(this.prefs.server, state);
      await navigator.clipboard.writeText(url);
      notice.setMessage(`Published v${state.lastVersion}. Link copied:\n${url}`);
    } catch (e) {
      notice.setMessage(`Publish failed: ${(e as Error).message}`);
    }
    window.setTimeout(() => notice.hide(), 6000);
  }

  async copyLink(file: TAbstractFile) {
    const state = this.prefs.shares[file.path];
    if (!state) return new Notice("Not published yet");
    await navigator.clipboard.writeText(shareUrl(this.prefs.server, state));
    new Notice("Share link copied");
  }

  async unpublish(file: TAbstractFile) {
    const state = this.prefs.shares[file.path];
    if (!state) return;
    try {
      await this.api().deleteShare(state.id);
    } catch (e) {
      if (!(e as Error).message.includes("not found")) return new Notice(`Unpublish failed: ${(e as Error).message}`);
    }
    delete this.prefs.shares[file.path];
    await this.saveSettings();
    await this.writeFrontmatter(file, undefined);
    new Notice("Unpublished");
  }

  /** Keep `share_link` in the note's frontmatter (notes only). */
  async writeFrontmatter(file: TAbstractFile, state: ShareState | undefined) {
    if (!this.prefs.writeFrontmatter || !(file instanceof TFile)) return;
    await this.app.fileManager.processFrontMatter(file, (fm) => {
      if (state) fm.share_link = shareUrl(this.prefs.server, state);
      else delete fm.share_link;
    });
  }
}

class SettingsTab extends PluginSettingTab {
  constructor(
    app: App,
    private plugin: NotePublish,
  ) {
    super(app, plugin);
  }

  display() {
    const { containerEl } = this;
    const s = this.plugin.prefs;
    const save = () => this.plugin.saveSettings();
    containerEl.empty();

    new Setting(containerEl)
      .setName("Server")
      .setDesc("URL of the note-publish server.")
      .addText((t) => t.setValue(s.server).onChange((v) => ((s.server = v.trim().replace(/\/+$/, "")), save())));

    new Setting(containerEl)
      .setName("Account")
      .setDesc(s.user ? `Logged in as ${s.user}` : "Not logged in")
      .addButton((b) => b.setButtonText("Log in").setCta().onClick(() => this.plugin.login()))
      .addButton((b) =>
        b.setButtonText("Log out").onClick(async () => {
          s.token = "";
          s.user = "";
          await save();
          this.display();
        }),
      );

    new Setting(containerEl)
      .setName("API token")
      .setDesc("Filled in by Log in. You can also paste a token from the dashboard.")
      .addText((t) => {
        t.inputEl.type = "password";
        t.setValue(s.token).onChange(async (v) => {
          s.token = v.trim();
          await save();
        });
      })
      .addButton((b) => b.setButtonText("Check").onClick(async () => (await this.plugin.checkLogin(), this.display())));

    new Setting(containerEl)
      .setName("Encrypt new shares")
      .setDesc("End-to-end encryption. The key is only in the link after #; the server cannot read the notes.")
      .addToggle((t) => t.setValue(s.encryptByDefault).onChange((v) => ((s.encryptByDefault = v), save())));

    new Setting(containerEl)
      .setName("Version history for new shares")
      .addDropdown((d) =>
        d
          .addOptions({ none: "Hidden", list: "Versions", diff: "Versions and diffs" })
          .setValue(s.historyMode)
          .onChange((v) => ((s.historyMode = v as HistoryMode), save())),
      );

    new Setting(containerEl)
      .setName("Write link to frontmatter")
      .setDesc("Store the share link in the share_link property of published notes.")
      .addToggle((t) => t.setValue(s.writeFrontmatter).onChange((v) => ((s.writeFrontmatter = v), save())));

    new Setting(containerEl)
      .setName("Ignore")
      .setDesc("Vault paths to skip, one glob per line (for example Private/** or **/*.excalidraw.md).")
      .addTextArea((t) => t.setValue(s.ignore).onChange((v) => ((s.ignore = v), save())));

    new Setting(containerEl)
      .setName("Preview image brand")
      .setDesc("Shown at the top of generated og:image cards.")
      .addText((t) => t.setValue(s.ogBrand).onChange((v) => ((s.ogBrand = v), save())));
  }
}
