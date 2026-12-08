<script lang="ts">
  import { page } from "$app/state";
  import { Badge, Container, Heading, Stack, Text } from "@cofob2/design-system-svelte";

  const titles: Record<number, string> = {
    401: "Sign in required",
    403: "Access denied",
    404: "Page not found",
    405: "Not allowed",
    413: "File is too large",
  };
  let status = $derived(page.status);
  let title = $derived(titles[status] ?? (status >= 500 ? "Something went wrong" : "Something is wrong with the request"));
  let message = $derived(
    status === 404
      ? "This page does not exist or the share was removed."
      : status >= 500
        ? "The server could not handle this request. Try again later."
        : (page.error?.message ?? ""),
  );
</script>

<svelte:head><title>{title}</title></svelte:head>

<Container>
  <div class="np-hero">
    <Stack gap="md" align="start">
      <Badge tone={status >= 500 ? "danger" : "neutral"}>Error {status}</Badge>
      <Heading level={1}>{title}</Heading>
      {#if message}<Text tone="muted">{message}</Text>{/if}
      <div class="cf-inline">
        <a class="cf-button" data-variant="primary" href="/">Go home</a>
        {#if status === 401 || status === 403}
          <a class="cf-button" data-variant="secondary" href="/login" data-sveltekit-reload>Log in</a>
        {/if}
      </div>
    </Stack>
  </div>
</Container>
