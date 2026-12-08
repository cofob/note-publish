<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { Alert, Badge, Button, Container, EmptyState, Heading, Select, Stack, Table, TextField } from "@cofob2/design-system-svelte";
  import { api, date } from "$lib/api";

  let { data } = $props();
  const historyOptions = [
    { value: "none", label: "Hidden" },
    { value: "list", label: "Versions" },
    { value: "diff", label: "Versions + diffs" },
  ];
  // Editable copies of slug and history mode, by share id.
  let edits = $state<Record<number, { slug: string; history_mode: string }>>({});
  $effect(() => {
    edits = Object.fromEntries(data.shares.map((s) => [s.id, { slug: s.slug, history_mode: s.history_mode }]));
  });
  let message = $state<{ tone: "success" | "danger"; text: string } | null>(null);

  async function save(id: number) {
    try {
      await api("PATCH", `/api/shares/${id}`, edits[id]);
      message = { tone: "success", text: "Share saved." };
      await invalidateAll();
    } catch (e) {
      message = { tone: "danger", text: (e as Error).message };
    }
  }

  async function remove(id: number) {
    if (!confirm("Delete this share and all its versions?")) return;
    await api("DELETE", `/api/shares/${id}`);
    await invalidateAll();
  }
</script>

<svelte:head><title>Shares</title></svelte:head>

<Container>
  <div class="np-content">
    <Stack gap="lg">
      <div class="np-heading-row">
        <Heading level={1}>Your shares</Heading>
        <a class="cf-button" data-variant="primary" href="/dashboard/new">New note</a>
      </div>
      {#if message}<Alert tone={message.tone} dismissible onDismiss={() => (message = null)}>{message.text}</Alert>{/if}
      {#if data.shares.length === 0}
        <EmptyState title="No shares yet" description="Write a new note here or publish from Obsidian with the Note Publish plugin." />
      {:else}
        <Table label="Shares" minWidth="60rem">
          <thead><tr><th>Share</th><th>Versions</th><th>Updated</th><th>Settings</th><th></th></tr></thead>
          <tbody>
            {#each data.shares as s (s.id)}
              <tr>
                <td>
                  <a class="cf-link" href="/s/{s.slug}">{s.title ?? s.slug}</a>
                  <div class="cf-inline np-badges">
                    <Badge size="sm">{s.kind}</Badge>
                    {#if s.encrypted}<Badge size="sm" tone="success">encrypted</Badge>{/if}
                  </div>
                </td>
                <td>{s.latest ?? 0}</td>
                <td>{date(s.updated_at)}</td>
                <td>
                  {#if edits[s.id]}
                    <form class="np-form-row np-share-settings" onsubmit={(e) => (e.preventDefault(), save(s.id))}>
                      <TextField label="Link" bind:value={edits[s.id].slug} required pattern="[A-Za-z0-9_\-]{'{'}3,64{'}'}" />
                      <Select label="History" bind:value={edits[s.id].history_mode} options={historyOptions} />
                      <Button variant="secondary" type="submit">Save</Button>
                    </form>
                  {/if}
                </td>
                <td>
                  <div class="cf-inline">
                    {#if s.kind === "note"}<a class="cf-button" data-variant="secondary" href="/dashboard/shares/{s.id}/edit">New version</a>{/if}
                    <Button variant="danger" onclick={() => remove(s.id)}>Delete</Button>
                  </div>
                </td>
              </tr>
            {/each}
          </tbody>
        </Table>
      {/if}
    </Stack>
  </div>
</Container>
