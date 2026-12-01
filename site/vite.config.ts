import { defineConfig } from "vite";

// The art's own server, `pnpm art:serve`: the film's pages and the link card are plain HTML under art/, which
// lean on src/styles.css, src/demo.json and the plates, and are photographed by `pnpm film` and `pnpm og`.
export default defineConfig({
  server: {
    host: "127.0.0.1",
    port: 4338,
    strictPort: true,
  },
});
