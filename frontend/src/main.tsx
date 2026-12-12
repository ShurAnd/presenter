import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { invoke } from '@tauri-apps/api/core';
import App from './App';
import './styles.css';

void invoke<number>('frontend_boot')
  .then((version) => console.info(`presentator frontend api=${version}`))
  .catch((error) => console.error(`frontend_boot failed: ${String(error)}`));

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
