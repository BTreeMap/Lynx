import React, { useCallback, useEffect, useMemo, useReducer } from 'react';
import type { ReactNode } from 'react';
import { isAxiosError } from 'axios';
import { forgetAll, get } from '#kit/answers.ts';
import { apiClient } from '../api';
import {
    authReducer,
    INITIALIZING,
    oauthClient,
    parseServerConfig,
    pendingCredential,
    UNREACHABLE_SERVER,
} from '../auth/model';
import { beginAuthorizationFlow, completeAuthorizationFlow, selectBearerToken } from '../auth/oidc';
import { clearToken, readToken, writeToken } from '../auth/tokenStore';
import { AuthContext, type AuthContextValue } from '../contexts/AuthContext';
import { ME } from '../sources';

const NO_CLIENT = 'This server has no OAuth settings. Ask the person who runs it to add them.';

/**
 * Interprets the authentication machine against the network and browser storage.
 *
 * The reducer decides which transitions exist; this decides when a request goes out.
 * Both effects below are *synchronisations* — "read the server's configuration", "read
 * the identity this credential names" — which is what an effect is for. Everything
 * caused by a user action happens instead inside the command that action invokes.
 */
export const AuthProvider: React.FC<{ children: ReactNode }> = ({ children }) => {
    const [state, dispatch] = useReducer(authReducer, INITIALIZING);

    // Read the server's auth configuration exactly once, on mount.
    useEffect(() => {
        const controller = new AbortController();
        apiClient.getAuthMode({ signal: controller.signal }).then(
            (response) => {
                if (controller.signal.aborted) return;
                dispatch({
                    type: 'configured',
                    config: parseServerConfig(response),
                    token: readToken(),
                });
            },
            (error: unknown) => {
                if (controller.signal.aborted) return;
                console.error('Failed to fetch auth mode:', error);
                dispatch({ type: 'configured', config: UNREACHABLE_SERVER, token: null });
            },
        );
        return () => controller.abort();
    }, []);

    const signOut = useCallback(() => {
        clearToken();
        forgetAll();
        dispatch({ type: 'signedOut' });
    }, []);

    /*
      The identity probe's dependency is the credential itself, flattened to a string so
      that the effect re-runs on a *different* credential and never merely on a new
      object. `null` means no probe is outstanding — the machine is still configuring,
      or anonymous, or already identified.
    */
    const credential = pendingCredential(state);
    const credentialKey =
        credential === null
            ? null
            : credential.tag === 'bearer'
              ? `bearer:${credential.token}`
              : 'ambient';

    useEffect(() => {
        if (credentialKey === null) return;
        let left = false;
        get(ME).then(
            (user) => {
                if (!left) dispatch({ type: 'identified', user });
            },
            (error: unknown) => {
                if (left) return;
                console.error('Failed to fetch user info:', error);
                // The server no longer takes this token, so only a new sign-in helps.
                if (isAxiosError(error) && error.response?.status === 401) signOut();
                // Otherwise the credential stands even when the identity cannot be read:
                // the API authorises every request on its own, so a failed probe degrades
                // the header and the admin affordances, not access itself.
                dispatch({ type: 'identified', user: null });
            },
        );
        return () => {
            left = true;
        };
    }, [credentialKey, signOut]);

    const client = oauthClient(state);

    const beginOAuthSignIn = useCallback(async () => {
        if (!client) {
            throw new Error(NO_CLIENT);
        }
        await beginAuthorizationFlow(client);
    }, [client]);

    const completeOAuthSignIn = useCallback(
        async (code: string, oauthState: string) => {
            if (!client) {
                throw new Error(NO_CLIENT);
            }
            const tokenResponse = await completeAuthorizationFlow({
                code,
                state: oauthState,
                config: client,
            });
            const token = selectBearerToken(tokenResponse);
            // Storage first: the interceptor reads it there, and the dispatch below is
            // what triggers the identity probe that will immediately need it.
            writeToken(token);
            forgetAll();
            dispatch({ type: 'signedIn', token });
        },
        [client],
    );

    const value = useMemo<AuthContextValue>(
        () => ({ state, signOut, beginOAuthSignIn, completeOAuthSignIn }),
        [state, signOut, beginOAuthSignIn, completeOAuthSignIn],
    );

    return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
};
