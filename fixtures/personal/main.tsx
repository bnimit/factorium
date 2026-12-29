import { createRoot } from "react-dom/client";
import { View } from "./View";
import { design } from "./design";
import "./style.css";

document.title = design.title;
createRoot(document.getElementById("app")!).render(<View />);
