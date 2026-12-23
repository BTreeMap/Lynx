import { Navigate, Route, Routes } from 'react-router-dom';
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

const Screens = () => {
    const { state } = useAuth();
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
