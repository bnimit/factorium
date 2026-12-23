import React from "react";
import { createRoot } from "react-dom/client";
import project from "./project.json";
import Layout from "./Layout";
import { openStore } from "../migrations/001.mjs";

document.title = project.title;
const root = createRoot(document.getElementById("app")!);
openStore(project.store).then(
  (db) => {
    db.close();
    root.render(
      <>
        <h1>{project.title}</h1>
        <p>Project scaffold · features pending</p>
        <Layout screens={project.screens} />
      </>,
    );
  },
  () =>
    root.render(
      <p role="alert">Local storage unavailable. Check access and reload.</p>,
    ),
);
