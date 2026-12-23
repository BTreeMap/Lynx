import { createContext } from 'react';
import type { AuthState } from '../auth/model';

/** One union. Consumers ask selectors in `auth/model.ts`. */
export interface AuthContextValue {
    readonly state: AuthState;
    /** Only with bearer token. */
    readonly signOut: () => void;
    /** Rejects without OAuth client. */
    readonly beginOAuthSignIn: () => Promise<void>;
    readonly completeOAuthSignIn: (code: string, state: string) => Promise<void>;
}

export const AuthContext = createContext<AuthContextValue | undefined>(undefined);
