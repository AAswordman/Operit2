import { createRoot } from "react-dom/client";

import { WorkflowApp } from "./app/WorkflowApp";

if (new URLSearchParams(location.search).get("lang") === "ru") { document.documentElement.lang = "ru"; document.title = "Рабочие процессы"; }

createRoot(document.getElementById("root")!).render(<WorkflowApp />);
