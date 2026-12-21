import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./fonts/fonts.css";
import "../../../../assets/dashboard.css";
import { App } from "./App";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
