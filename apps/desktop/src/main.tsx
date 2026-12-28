import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { inApp } from "./lib/core";
import "./style.css";

const theme = localStorage.getItem("weir-theme");
if (theme === "light") document.documentElement.dataset.theme = "light";
if (inApp) document.documentElement.classList.add("in-app");
createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
