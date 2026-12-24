import { useEffectEvent, useLayoutEffect, useRef } from 'react';
import { Navigate, Route, Routes, useLocation, useNavigationType } from 'react-router-dom';
import { isAuthorized, isBooting } from './auth/model';
import { AuthProvider } from './components/AuthProvider';
import { Dashboard } from './components/Dashboard';
import { LinkPage } from './components/LinkPage';
import { Login } from './components/Login';
import { OAuthCallback } from './components/OAuthCallback';
import { useAuth } from './hooks/useAuth';

export const App = () => (
    <AuthProvider>
        <Screens />
    </AuthProvider>
);

// New page starts at top. Same page with other filters keeps place, and browser does for Back and Forward.
const usePlace = () => {
    const { key, pathname } = useLocation();
    const how = useNavigationType();
    const shown = useRef(pathname);
    const arrive = useEffectEvent(() => {
        const stays = how === 'POP' || (how === 'REPLACE' && pathname === shown.current);
        shown.current = pathname;
        if (!stays) window.scrollTo(0, 0);
    });
    useLayoutEffect(() => arrive(), [key]);
};

const Screens = () => {
    const { state } = useAuth();
    usePlace();
    if (isBooting(state)) return null;

    return (
        <Routes>
            <Route path="/auth/callback" element={<OAuthCallback />} />
            {isAuthorized(state) ? (
                <>
                    <Route path="/" element={<Dashboard />} />
                    <Route path="/url/:shortCode/edit?" element={<LinkPage />} />
                    <Route path="*" element={<Navigate to="/" replace />} />
                </>
            ) : (
                <Route path="*" element={<Login />} />
            )}
        </Routes>
    );
};
