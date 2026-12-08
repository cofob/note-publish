import adapter from "@sveltejs/adapter-static";

/** @type {import('@sveltejs/kit').Config} */
export default {
  kit: {
    // Single-page app: the Rust server serves the 200.html shell with og tags and page data.
    adapter: adapter({ pages: "build", assets: "build", fallback: "200.html", strict: false }),
  },
};
