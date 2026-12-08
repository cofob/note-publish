<script lang="ts">
  import "@cofob2/design-system-css/index.css";
  import "../app.css";
  import { page } from "$app/state";
  import { createCopyController } from "@cofob2/design-system-css";
  import {
    AppShell,
    BlueLine,
    Footer,
    Navbar,
    SkipLink,
    ThemeProvider,
    ThemeToggle,
    type LinkItem,
    type ThemePreference,
  } from "@cofob2/design-system-svelte";
  import { onMount, type Snippet } from "svelte";
  import { boot } from "$lib/boot";

  let { children }: { children: Snippet } = $props();

  let preference = $state<ThemePreference>(
    (["light", "dark", "system"] as const).find((p) => p === localStorage.getItem("cf-theme")) ?? "system",
  );
  let links = $derived<LinkItem[]>(
    boot.user
      ? [
          { label: "Shares", href: "/dashboard", current: page.url.pathname === "/dashboard" },
          { label: "New note", href: "/dashboard/new", current: page.url.pathname === "/dashboard/new" },
          { label: "Tokens", href: "/dashboard/tokens", current: page.url.pathname === "/dashboard/tokens" },
        ]
      : [],
  );

  // Copy buttons inside rendered notes use the design system controller.
  onMount(() => {
    const copy = createCopyController(document);
    return () => copy.destroy();
  });

  async function logout() {
    await fetch("/logout", { method: "POST", credentials: "same-origin" });
    location.href = "/";
  }
</script>

{#snippet brand()}<BlueLine>{boot.site}</BlueLine>{/snippet}
{#snippet actions()}
  {#if boot.user}
    <button class="cf-button" data-variant="ghost" type="button" title="Signed in as {boot.user.name}" onclick={logout}>Log out</button>
  {:else}
    <a class="cf-button" data-variant="primary" href="/login" data-sveltekit-reload>Log in</a>
  {/if}
  <ThemeToggle {preference} onPreferenceChange={(p) => (preference = p)} />
{/snippet}

<ThemeProvider bind:preference>
  <AppShell>
    <SkipLink>Skip to main content</SkipLink>
    <Navbar brand={boot.site} brandHref="/" brandContent={brand} {links} {actions} collapseAt="tablet" />
    <main id="main-content" tabindex="-1">
      {@render children()}
    </main>
    <Footer
      brand={boot.site}
      description="Notes shared from Obsidian."
      groups={[
        {
          title: "Project",
          links: [
            { label: "Source code", href: "https://github.com/cofob/note-publish", external: true },
            { label: "License", href: "https://cofob.dev/license/", external: true },
          ],
        },
      ]}
      copyright="Copyright © 2026-present cofob (Egor Ternovoi)"
    />
  </AppShell>
</ThemeProvider>
