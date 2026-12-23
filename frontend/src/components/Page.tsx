import type { ReactNode } from 'react';
import { Link } from 'react-router-dom';
import { ChevronLeft, LogOut } from 'lucide-react';
import { CopyItem } from '#kit/Copy.tsx';
import { Menu, MenuItem } from '#kit/Menu.tsx';
import { Avatar } from '#kit/Tile.tsx';
import { readAhead } from '#kit/useAnswer.ts';
import { shortId } from '#kit/words.ts';
import { authMode, currentUser } from '../auth/model';
import { useAuth } from '../hooks/useAuth';
import { sourcesOf } from '../sources';

const ahead = (to: string) => readAhead(() => sourcesOf(new URL(to, window.location.origin)));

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
    // Without authentication there is nobody to show.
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
            <CopyItem text={user.user_id}>Copy user ID</CopyItem>
            {authMode(state) === 'oauth' && (
                <MenuItem icon={LogOut} onSelect={signOut}>
                    Sign out
                </MenuItem>
            )}
        </Menu>
    );
};
