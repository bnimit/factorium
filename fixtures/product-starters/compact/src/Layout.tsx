import React from "react";

export default function Layout({
  screens,
}: {
  screens: { requirement: string; caption: string }[];
}) {
  return (
    <ul>
      {screens.map((s) => (
        <li key={s.requirement}>{s.caption}</li>
      ))}
    </ul>
  );
}
