import type { ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { ChevronLeft, LogOut } from 'lucide-react';
import { Avatar, CopyMenuItem, Menu, MenuItem, shortId, speculate } from 'noiseless';
import { authMode, currentUser } from '../auth/model';
import { useAuth } from '../hooks/useAuth';
import { sourcesOf } from '../sources';

const ahead = (to: string) => speculate(() => sourcesOf(new URL(to, window.location.origin)));

export const Page = ({ back, children }: { back?: string; children: ReactNode }) => (
    <div className="page">
        <header>
            {back && (
                <Link {...ahead(back)} to={back} className="button icon back" title="Back" aria-label="Back">
                    <ChevronLeft size={24} aria-hidden />
                </Link>
            )}
            <Link {...ahead('/')} to="/" className="app">
                <img src="/favicon.svg" alt="" width={36} height={36} />
                Lynx
            </Link>
            <Account />
        </header>
        <main>{children}</main>
    </div>
);

const Account = () => {
    const { state, signOut } = useAuth();
    const user = currentUser(state);
    // `AUTH_MODE=none`: nobody to show.
    if (!user?.user_id) return null;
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
