import { createContext } from "react";

// Closes menu around item.
export const CloseMenu = createContext<() => void>(() => {});
