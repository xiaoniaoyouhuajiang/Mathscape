import { getCurrentWebview } from "@tauri-apps/api/webview";

const isTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/**
 * Files dropped on the window go to the same import as the file picker.
 * Only the drop is handled; a failing listener leaves the picker usable.
 */
export function installMaterialDrop(onDrop: (paths: string[]) => void): void {
  if (!isTauri()) return;
  try {
    void getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type === "drop") onDrop(event.payload.paths);
    }).catch((error) => console.error("material drop listener failed", error));
  } catch (error) {
    console.error("material drop listener failed", error);
  }
}
