<script lang="ts">
  import { page } from "$app/state";
  import { Alert, Breadcrumbs, Text } from "@cofob2/design-system-svelte";
  import { date } from "$lib/api";
  import { encryptedFiles, plainFiles, type ShareFiles } from "$lib/download";
  import { encryptedNote, encryptedTree, lazyAssets, type EncryptedShare } from "$lib/encrypted";
  import { enhanceNote } from "$lib/enhance";
  import type { NoteView, TreeItem } from "$lib/types";
  import Downloads from "./Downloads.svelte";
  import Tree from "./Tree.svelte";

  let { view, share }: { view: NoteView; share?: Promise<EncryptedShare> } = $props();

  const secret = () => page.url.hash.slice(1);
  const withKey = (href: string) => (view.share.encrypted && secret() ? `${href}#${secret()}` : href);

  let title = $state("");
  let html = $state("");
  let noteId = $state("");
  let notePath = $state("");
  let rootTitle = $state("");
  let stats = $state("");
  let tree = $state<TreeItem[]>([]);
  let files = $state<ShareFiles | undefined>();
  let failed = $state("");
  let opened: EncryptedShare | undefined;
  let article: HTMLElement | undefined = $state();

  // Plain notes come rendered from the server; encrypted ones are decrypted here.
  $effect(() => {
    const path = page.url.pathname;
    failed = "";
    if (!view.share.encrypted) {
      title = view.note!.title;
      html = view.note!.html;
      noteId = view.note!.id;
      notePath = view.note!.path;
      rootTitle = view.share.title ?? title;
      tree = view.tree;
      files = plainFiles(view.base);
      return;
    }
    if (!share) {
      failed = "This note is encrypted. Open the full link, including the part after #.";
      return;
    }
    share
      .then(async (e) => {
        const note = await encryptedNote(e, path);
        opened = e;
        tree = encryptedTree(e);
        files = encryptedFiles(e);
        title = note.title;
        noteId = note.entry.id;
        notePath = note.entry.path;
        rootTitle = e.manifest.title;
        html = note.html;
      })
      .catch(() => (failed = "Could not decrypt this note. The link may be incomplete or wrong."));
  });

  // After the HTML is in the page: decrypt media lazily, keep the key in links, enhance.
  $effect(() => {
    if (!article || !html) return;
    void html;
    let stop: (() => void) | undefined;
    if (view.share.encrypted && opened) {
      stop = lazyAssets(opened, article);
      for (const a of article.querySelectorAll<HTMLAnchorElement>(`a[href^="/s/${view.share.slug}"]`)) {
        const url = new URL(a.href, location.href);
        if (!url.pathname.includes("/-/f/")) a.href = withKey(url.pathname);
      }
    }
    enhanceNote(article);
    const text = article.textContent ?? "";
    const words = text.match(/[\p{L}\p{N}]+/gu)?.length ?? 0;
    stats = `${words.toLocaleString("en")} words · ${text.length.toLocaleString("en")} characters`;
    return stop;
  });

  let current = $derived(page.url.pathname);
  // Breadcrumbs: share, then the folders of the note (Obsidian shows the same above a note).
  let crumbs = $derived.by(() => {
    const folders = view.share.kind === "folder" ? notePath.split("/").slice(0, -1) : [];
    const isIndex = !folders.length && title === rootTitle;
    const root = view.share.kind === "folder" && !isIndex ? [{ label: rootTitle, href: withKey(`/s/${view.share.slug}`) }] : [];
    return [...root, ...folders.map((label) => ({ label })), { label: title, current: true }];
  });
</script>

<svelte:head>{#if title}<title>{title}</title>{/if}</svelte:head>

<div class="np-workspace">
  {#if tree.length}
    <Tree items={tree} {current} href={withKey} title={rootTitle} />
  {/if}
  <div class="np-main">
    <header class="np-view-header">
      {#if title}<Breadcrumbs items={crumbs} label="Note path" />{/if}
      <div class="np-view-actions">
        {#if view.share.history_mode !== "none"}
          <a
            class="cf-icon-button"
            data-variant="ghost"
            data-size="sm"
            aria-label="Version history"
            title="Version history"
            href={withKey(`/s/${view.share.slug}/-/history`)}
          >
            <svg class="np-icon" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" /><path d="M3 3v5h5" /><path d="M12 7v5l4 2" />
            </svg>
          </a>
        {/if}
        {#if files && noteId}<Downloads {files} {noteId} />{/if}
      </div>
    </header>
    <div class="np-view">
      {#if view.pinned}
        <Alert tone="warning">
          This is version {view.version.number} from {date(view.version.created_at)}.
          <a class="cf-link" href={withKey(`/s/${view.share.slug}`)}>Open the latest version</a>
        </Alert>
      {/if}
      {#if failed}
        <Alert tone="danger">{failed}</Alert>
      {:else}
        <h1 class="np-title">{title}</h1>
        {#if html}
          <article class="cf-prose np-note" data-size="default" bind:this={article}>{@html html}</article>
        {:else}
          <Text tone="muted">Decrypting…</Text>
        {/if}
      {/if}
    </div>
    <footer class="np-status">
      <span>Version {view.version.number} · {date(view.version.created_at)}{view.version.message ? ` · ${view.version.message}` : ""}</span>
      {#if stats}<span>{stats}</span>{/if}
    </footer>
  </div>
</div>
