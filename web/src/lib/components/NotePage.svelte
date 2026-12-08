<script lang="ts">
  import { page } from "$app/state";
  import { Alert, Heading, Text } from "@cofob2/design-system-svelte";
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
    return stop;
  });

  let current = $derived(page.url.pathname);
</script>

<svelte:head>{#if title}<title>{title}</title>{/if}</svelte:head>

<div class="np-layout">
  {#if tree.length}
    <Tree items={tree} {current} href={withKey} />
  {/if}
  <div class="np-main cf-stack">
    {#if view.pinned}
      <Alert tone="warning">
        This is version {view.version.number} from {date(view.version.created_at)}.
        <a class="cf-link" href={withKey(`/s/${view.share.slug}`)}>Open the latest version</a>
      </Alert>
    {/if}
    {#if failed}
      <Alert tone="danger">{failed}</Alert>
    {:else}
      <Heading level={1}><span class="np-title">{title}</span></Heading>
      {#if html}
        <article class="cf-prose np-note" data-size="default" bind:this={article}>{@html html}</article>
      {:else}
        <Text tone="muted">Decrypting…</Text>
      {/if}
    {/if}
    <Text tone="muted" size="sm">
      Version {view.version.number} · {date(view.version.created_at)}{view.version.message ? ` · ${view.version.message}` : ""}
      {#if view.share.history_mode !== "none"}
        · <a class="cf-link" href={withKey(`/s/${view.share.slug}/-/history`)}>History</a>
      {/if}
    </Text>
    {#if files && noteId}<Downloads {files} {noteId} />{/if}
  </div>
</div>
