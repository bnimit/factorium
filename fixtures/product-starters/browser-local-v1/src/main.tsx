import React from "react";
import { createRoot } from "react-dom/client";

function Blank() {
  React.useEffect(() => {
    document.body.dataset.ready = "yes";
  }, []);
  return null;
}

createRoot(document.getElementById("app")!).render(<Blank />);
