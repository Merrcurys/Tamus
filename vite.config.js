import { svelte } from "@sveltejs/vite-plugin-svelte";
export default {
  plugins: [svelte()],
  server: { watch: { ignored: ["**/src-tauri/**", "**/checks/build/**", "**/.local/**"] } },
};
