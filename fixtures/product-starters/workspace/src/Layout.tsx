import React, { useState } from "react";

export default function Layout({
  screens,
}: {
  screens: { requirement: string; caption: string }[];
}) {
  const [selected, select] = useState<number>();
  return selected === undefined ? (
    <nav>
      {screens.map((s, i) => (
        <button key={s.requirement} onClick={() => select(i)}>
          {s.caption}
        </button>
      ))}
    </nav>
  ) : (
    <section>
      <button onClick={() => select(undefined)}>Back</button>
      <h2>{screens[selected].caption}</h2>
    </section>
  );
}
