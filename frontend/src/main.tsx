import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { BrowserRouter } from 'react-router-dom';
import 'noiseless/kit.css';
import './index.css';
import { answers } from 'noiseless';
import { App } from './App.tsx';
import { ME, sourcesOf } from './sources.ts';

// Together with sign-in check, not after it.
answers.ahead(ME, ...sourcesOf(window.location));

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
