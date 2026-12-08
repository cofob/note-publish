<script lang="ts">
  import { page } from "$app/state";
  import { Card, Container, Heading, Stack, Text, TextField } from "@cofob2/design-system-svelte";
  import { boot } from "$lib/boot";

  let device = $state("Obsidian");
</script>

<svelte:head><title>Connect Obsidian</title></svelte:head>

<Container size="narrow">
  <div class="np-content">
    <Card padding="lg">
      <!-- A real form post: the server answers with a redirect to obsidian://. -->
      <form method="post" action="/auth/plugin" data-sveltekit-reload>
        <Stack gap="md">
          <Heading level={1}>Connect Obsidian</Heading>
          <Text>The Note Publish plugin asks for access to publish notes as <strong>{boot.user?.name}</strong>.</Text>
          <input type="hidden" name="state" value={page.url.searchParams.get("state") ?? ""} />
          <TextField label="Device name" name="name" bind:value={device} />
          <div class="cf-inline">
            <button class="cf-button" data-variant="primary" type="submit">Authorize</button>
            <a class="cf-button" data-variant="ghost" href="/dashboard">Cancel</a>
          </div>
        </Stack>
      </form>
    </Card>
  </div>
</Container>
