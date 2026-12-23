import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { BrowserRouter } from 'react-router-dom';
import '#kit/kit.css';
import './index.css';
import { ahead } from '#kit/answers.ts';
import { App } from './App.tsx';
import { ME, sourcesOf } from './sources.ts';

// Together with sign-in check, not after it.
ahead(ME, ...sourcesOf(window.location));

const container = document.getElementById('root');
if (container === null) {
    throw new Error('Missing #root element: index.html and main.tsx have diverged.');
}

createRoot(container).render(
    <StrictMode>
        <BrowserRouter>
            <App />
        </BrowserRouter>
    </StrictMode>,
);
