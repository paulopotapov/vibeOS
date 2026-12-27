import React, { useState } from "react";
import { createRoot } from "react-dom/client";
import "./style.css";

function Project() {
  const [count, setCount] = useState<number>(0);

  return (
    <main>
      <h1>Projeto Live</h1>
      <p>Experiência React e TypeScript no Navegador do vibeOS.</p>
      <button onClick={() => setCount(count + 1)}>Cliques: {count}</button>
    </main>
  );
}

const app = document.getElementById("app");
if (app) createRoot(app).render(<Project />);
