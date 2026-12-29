import type { MouseEvent, ReactNode } from 'react';
import { Link, useNavigate } from 'react-router-dom';
import { ChevronLeft, LogOut } from 'lucide-react';
import { Avatar, CopyMenuItem, Menu, MenuItem, shortId, speculate } from 'noiseless';
import { authMode, currentUser } from '../auth/model';
import { useAuth } from '../hooks/useAuth';
import { sourcesOf } from '../sources';

const ahead = (to: string) => speculate(() => sourcesOf(new URL(to, window.location.origin)));

/** `back`: list that arrow leads to. `cameFromIt`: then it is browser's Back, which keeps place in list. */
export const Page = ({ back, cameFromIt = false, children }: { back?: string; cameFromIt?: boolean; children: ReactNode }) => (
    <div className="page">
        <header>
            {back && <Back to={back} isStep={cameFromIt} />}
            <Link {...ahead('/')} to="/" className="app">
                <img src="/favicon.svg" alt="" width={36} height={36} />
                Lynx
            </Link>
            <Account />
        </header>
        <main>{children}</main>
    </div>
);

const Back = ({ to, isStep }: { to: string; isStep: boolean }) => {
    const navigate = useNavigate();
    const step = (event: MouseEvent) => {
        // Pressed with a key, it opens a tab.
        if (!isStep || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        void navigate(-1);
    };
    return (
        <Link {...ahead(to)} to={to} onClick={step} className="button icon back" title="Back" aria-label="Back">
            <ChevronLeft size={24} aria-hidden />
        </Link>
    );
};

const Account = () => {
    const { state, signOut } = useAuth();
    const user = currentUser(state);
    // `AUTH_MODE=none`: nobody to show.
    if (!user) return null;
    const name = user.email ?? shortId(user.user_id);
    return (
        <Menu
            label={name}
            trigger={<Avatar id={user.user_id} />}
            head={
                <div className="who">
                    <Avatar id={user.user_id} large />
                    <span className="cut">{name}</span>
                    {user.is_admin && <span className="soft small">Admin</span>}
                </div>
            }
        >
            <CopyMenuItem text={user.user_id}>Copy user ID</CopyMenuItem>
            {authMode(state) === 'oauth' && (
                <MenuItem icon={LogOut} onSelect={signOut}>
                    Sign out
                </MenuItem>
            )}
        </Menu>
    );
};
