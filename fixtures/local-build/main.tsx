import { createRoot } from "react-dom/client";
import { View } from "./View";
import "./style.css";
document.title = "__TITLE__";
createRoot(document.getElementById("app")!).render(<View />);
