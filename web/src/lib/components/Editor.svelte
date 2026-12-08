<script lang="ts" module>
  export interface EditShare {
    id: number;
    slug: string;
    kind: "note" | "folder";
    encrypted: number;
    latest: number | null;
    title: string | null;
  }
</script>

<script lang="ts">
  import { replaceState } from "$app/navigation";
  import { page } from "$app/state";
  import { untrack } from "svelte";
  import {
    Alert,
    Button,
    CodeBlock,
    Container,
    FileUpload,
    Heading,
    Inline,
    Select,
    Stack,
    Switch,
    Text,
    Textarea,
    TextField,
  } from "@cofob2/design-system-svelte";
  import { api } from "$lib/api";
  import { boot } from "$lib/boot";
  import { decrypt, deriveKeys, fromBase64Url, newSecret, type ShareKeys } from "$lib/crypto";
  import { fetchBytes, loadRender } from "$lib/encrypted";
  import { enhanceNote } from "$lib/enhance";
  import { excerpt, ogImage } from "$lib/og";
  import { isNote, publishVersion, type KeptFile, type Manifest, type Transport, type VersionFile } from "$lib/publish";

  let { share }: { share?: EditShare } = $props();

  const te = new TextEncoder();
  const td = new TextDecoder();
  const transport: Transport = {
    prepare: (id, files) => api("POST", `/api/shares/${id}/versions/prepare`, { files }),
    upload: (sha, data) => api("PUT", `/api/blobs/${sha}`, data),
    commit: (id, files, message, title) => api("POST", `/api/shares/${id}/versions`, { files, message, title }),
  };

  // Share being edited; set after the first publish of a new note so the next one adds a version.
  let shareId = $state(untrack(() => share?.id));
  let slug = $state(untrack(() => share?.slug ?? ""));
  let encrypted = $state(untrack(() => Boolean(share?.encrypted)));
  let title = $state("");
  let text = $state("");
  let newFiles = $state<File[]>([]);
  let kept = $state<KeptFile[]>([]);
  let historyMode = $state("none");
  let customSlug = $state("");
  let message = $state("");
  let secret = $state<string | undefined>();
  let keyInput = $state("");
  let needKey = $state(false);
  let index = $state<string | undefined>();
  let status = $state("");
  let busy = $state(false);
  let result = $state<{ link: string; version: number; newKey: boolean } | null>(null);
  let previewHtml = $state("");
  let preview: HTMLElement | undefined = $state();
  let keys: ShareKeys | undefined;

  const historyOptions = [
    { value: "none", label: "Hidden" },
    { value: "list", label: "Versions" },
    { value: "diff", label: "Versions + diffs" },
  ];

  /** Secret from `#key` or from a pasted share link. */
  function secretFrom(value: string): string | undefined {
    const key = (value.includes("#") ? value.slice(value.indexOf("#") + 1) : value).trim();
    try {
      return fromBase64Url(key).length === 32 ? key : undefined;
    } catch {
      return undefined;
    }
  }

  /** Attachments: new files under unique names, then files kept from the last version. */
  let attachments = $derived.by(() => {
    const keptPaths = new Set(kept.map((k) => k.entry.path));
    const fresh = newFiles.map((file) => {
      let path = file.name;
      for (let n = 1; keptPaths.has(path) || isNote(path); n++) path = file.name.replace(/(\.[^.]*)?$/, ` ${n}$1`);
      keptPaths.add(path);
      return { path, file };
    });
    return [...fresh, ...kept.map((k) => ({ path: k.entry.path, kept: k }))];
  });

  const indexPath = () => index ?? `${title.trim().replace(/[\\/:*?"<>|#^[\]]/g, "-") || "Note"}.md`;

  /** Link map so `![[name]]` and `![[path]]` resolve to attachments. */
  function links(note: string) {
    const map: Record<string, string> = {};
    for (const a of attachments) {
      map[a.path] = a.path;
      map[a.path.split("/").pop()!] = a.path;
      if (isNote(a.path)) map[a.path.replace(/\.md$/i, "")] = a.path;
    }
    return { [note]: map };
  }

  async function load() {
    if (!share?.latest) return;
    if (encrypted) {
      secret = secretFrom(page.url.hash.slice(1));
      if (!secret) {
        needKey = true;
        return;
      }
      keys = await deriveKeys(secret);
    }
    const open = async (b: Uint8Array<ArrayBuffer>) => (keys ? decrypt(keys, b) : b);
    const base = `/s/${share.slug}`;
    const manifest: Manifest = JSON.parse(td.decode(await open(await fetchBytes(`${base}/-/manifest`))));
    const files = await api<VersionFile[]>("GET", `/api/shares/${share.id}/versions/${share.latest}/files`);
    const keptFiles: KeptFile[] = [];
    for (const entry of manifest.files) {
      const file = files.find((f) => f.path === entry.id);
      if (entry.path === manifest.index) {
        text = td.decode(await open(await fetchBytes(`${base}/-/f/${encodeURIComponent(entry.id)}`)));
      } else if (file) {
        keptFiles.push({ entry: { ...entry, size: file.size }, file });
      }
    }
    kept = keptFiles;
    index = manifest.index;
    title = manifest.title;
  }

  $effect(() => {
    if (!share) return;
    load().catch((e) => (status = `Could not load the note: ${(e as Error).message}`));
  });

  $effect(() => {
    if (!needKey) return;
    const s = secretFrom(keyInput);
    if (!s) return;
    secret = s;
    needKey = false;
    load().catch((e) => (status = `Could not load the note: ${(e as Error).message}`));
  });

  async function showPreview() {
    const render = await loadRender();
    const note = indexPath();
    const files = [
      { path: note, id: note, mime: "text/markdown", size: 0 },
      ...attachments.map((a) => ({
        path: a.path,
        id: a.path,
        mime: "file" in a ? a.file!.type : a.kept!.entry.mime,
        size: 0,
      })),
    ];
    const manifest = { title, index: note, files, links: links(note) };
    const template = document.createElement("template");
    template.innerHTML = render.renderNote(JSON.stringify(manifest), "/preview", note, { [note]: text });
    // Show local files from memory and kept files from the server.
    await Promise.all(
      [...template.content.querySelectorAll<HTMLElement>("[data-asset]")].map(async (el) => {
        const a = attachments.find((x) => x.path === el.dataset.asset);
        if (!a) return;
        let blob: Blob;
        if ("file" in a) blob = a.file!;
        else {
          const bytes = await fetchBytes(`/s/${slug}/-/f/${encodeURIComponent(a.kept!.entry.id)}`);
          blob = new Blob([keys ? await decrypt(keys, bytes) : bytes], { type: a.kept!.entry.mime });
        }
        el.setAttribute(el instanceof HTMLAnchorElement ? "href" : "src", URL.createObjectURL(blob));
      }),
    );
    previewHtml = template.innerHTML;
  }

  $effect(() => {
    if (preview && previewHtml) enhanceNote(preview);
  });

  async function publish(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    status = "";
    try {
      const created = !shareId;
      if (!shareId) {
        const s = await api<{ id: number; slug: string }>("POST", "/api/shares", {
          kind: "note",
          encrypted,
          history_mode: historyMode,
          slug: customSlug.trim() || undefined,
        });
        shareId = s.id;
        slug = s.slug;
        secret = encrypted ? newSecret() : undefined;
      }
      const note = indexPath();
      const noteTitle = title.trim() || "Note";
      const files = [{ path: note, mime: "text/markdown", data: te.encode(text) }];
      for (const a of attachments) {
        if ("file" in a) {
          files.push({ path: a.path, mime: a.file!.type || "application/octet-stream", data: new Uint8Array(await a.file!.arrayBuffer()) });
        }
      }
      const og = secret
        ? undefined
        : new Uint8Array(
            await ogImage({
              site: boot.ogBrand,
              title: noteTitle,
              description: excerpt(text),
              host: location.host,
              font: await fetch("/assets/manrope.woff2").then((r) => r.arrayBuffer()).catch(() => undefined),
            }),
          );
      const res = await publishVersion(
        transport,
        {
          shareId,
          secret,
          title: noteTitle,
          index: note,
          links: links(note),
          files,
          kept: attachments.flatMap((a) => ("kept" in a ? [a.kept!] : [])),
          message: message.trim() || undefined,
          og,
        },
        (t) => (status = t),
      );
      index = note;
      status = "";
      result = { link: `${location.origin}/s/${slug}${secret ? `#${secret}` : ""}`, version: res.number, newKey: created && !!secret };
      if (created) replaceState(`/dashboard/shares/${shareId}/edit${secret ? `#${secret}` : ""}`, {});
    } catch (err) {
      status = `Publish failed: ${(err as Error).message}`;
    } finally {
      busy = false;
    }
  }
</script>

<svelte:head><title>{share ? "New version" : "New note"}</title></svelte:head>

<Container>
  <div class="np-content np-editor">
    <form onsubmit={publish}>
      <Stack gap="lg">
        <Heading level={1}>{share ? `New version of ${share.title ?? share.slug}` : "New note"}</Heading>
        {#if needKey}
          <TextField
            label="Share link with key"
            description="This share is encrypted. Paste its full link to edit it."
            bind:value={keyInput}
            placeholder="https://…/s/slug#key"
          />
        {/if}
        <TextField label="Title" bind:value={title} required placeholder="My note" />
        <Textarea
          label="Markdown"
          bind:value={text}
          rows={18}
          placeholder="Write Obsidian-flavoured markdown. Embed attachments with ![[file.png]]."
        />
        <FileUpload
          label="Attachments"
          multiple
          bind:files={newFiles}
          prompt="Drop files here or choose files"
          hint="Images, video, audio or any file. Embed them with ![[name]]."
        />
        {#if attachments.length}
          <ul class="np-file-list">
            {#each attachments as a (a.path)}
              <li class="np-file">
                <code>![[{a.path}]]</code>
                {#if "kept" in a}
                  <Button variant="ghost" size="sm" onclick={() => (kept = kept.filter((k) => k !== a.kept))}>Remove</Button>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if !share}
          <Switch label="Encrypt" description="The key is only in the link." bind:checked={encrypted} />
          <Inline gap="md" align="end">
            <Select label="History for readers" bind:value={historyMode} options={historyOptions} />
            <TextField label="Custom link (optional)" bind:value={customSlug} placeholder="my-note" pattern="[A-Za-z0-9_\-]{'{'}3,64{'}'}" />
          </Inline>
        {/if}
        <TextField label="Version message (optional)" bind:value={message} />
        <Inline gap="sm">
          <Button type="submit" loading={busy}>Publish</Button>
          <Button variant="secondary" type="button" onclick={showPreview}>Preview</Button>
          {#if status}<Text tone="muted" size="sm">{status}</Text>{/if}
        </Inline>
        {#if result}
          <Alert tone="success" title="Published version {result.version}">
            <Stack gap="sm">
              {#if result.newKey}<span>Save this link: the key is not stored on the server.</span>{/if}
              <CodeBlock code={result.link} copyable />
              <a class="cf-link" href={result.link} target="_blank" rel="noreferrer">Open</a>
            </Stack>
          </Alert>
        {/if}
        {#if previewHtml}
          <article class="cf-prose np-note" data-size="default" bind:this={preview}>{@html previewHtml}</article>
        {/if}
      </Stack>
    </form>
  </div>
</Container>
