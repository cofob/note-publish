<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import { Alert, Button, CodeBlock, Container, Heading, Stack, Table, Text, TextField } from "@cofob2/design-system-svelte";
  import { api, date } from "$lib/api";

  let { data } = $props();
  let name = $state("");
  let created = $state<string | null>(null);

  async function create(e: SubmitEvent) {
    e.preventDefault();
    created = (await api<{ token: string }>("POST", "/api/tokens", { name })).token;
    name = "";
    await invalidateAll();
  }

  async function revoke(id: number) {
    if (!confirm("Revoke this token?")) return;
    await api("DELETE", `/api/tokens/${id}`);
    await invalidateAll();
  }
</script>

<svelte:head><title>API tokens</title></svelte:head>

<Container>
  <div class="np-content">
    <Stack gap="lg">
      <Heading level={1}>API tokens</Heading>
      <Text tone="muted">
        The Obsidian plugin gets a token when you log in from its settings. You can also create a token here and paste it
        into the plugin.
      </Text>
      {#if created}
        <Alert tone="success" title="New token">
          <Stack gap="sm">
            <span>Copy it now, it is shown only once.</span>
            <CodeBlock code={created} copyable />
          </Stack>
        </Alert>
      {/if}
      <form class="np-form-row" onsubmit={create}>
        <TextField label="Name" bind:value={name} placeholder="Laptop vault" required />
        <Button type="submit">Create token</Button>
      </form>
      {#if data.tokens.length}
        <Table label="Tokens">
          <thead><tr><th>Name</th><th>Created</th><th>Last used</th><th></th></tr></thead>
          <tbody>
            {#each data.tokens as t (t.id)}
              <tr>
                <td>{t.name}</td>
                <td>{date(t.created_at)}</td>
                <td>{t.last_used_at ? date(t.last_used_at) : "never"}</td>
                <td><Button variant="danger" onclick={() => revoke(t.id)}>Revoke</Button></td>
              </tr>
            {/each}
          </tbody>
        </Table>
      {/if}
    </Stack>
  </div>
</Container>
