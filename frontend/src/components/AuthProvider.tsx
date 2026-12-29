import React, { useCallback, useEffect, useMemo, useReducer } from 'react';
import type { ReactNode } from 'react';
import { answers } from 'noiseless';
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
import { statusOf } from '../utils/errorHandling';

const NO_CLIENT = 'OAuth is not configured';

/** Reducer says which transitions exist, this says when a request goes out. */
export const AuthProvider: React.FC<{ children: ReactNode }> = ({ children }) => {
    const [state, dispatch] = useReducer(authReducer, INITIALIZING);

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
        answers.forget();
        dispatch({ type: 'signedOut' });
    }, []);

    /* String, so effect runs for other credential, never for new object. `null`: nothing to ask. */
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
        answers.get(ME).then(
            (user) => {
                if (!left) dispatch({ type: 'identified', user });
            },
            (error: unknown) => {
                if (left) return;
                console.error('Failed to fetch user info:', error);
                // Server refuses token: only new sign-in helps.
                if (statusOf(error) === 401) signOut();
                // API checks each request itself, so failed probe takes no access away.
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
        async (code: string, oauthState: string): Promise<string> => {
            if (!client) {
                throw new Error(NO_CLIENT);
            }
            const { tokens, place } = await completeAuthorizationFlow({
                code,
                state: oauthState,
                config: client,
            });
            const token = selectBearerToken(tokens);
            // Storage first: dispatch starts probe, which reads token there.
            writeToken(token);
            answers.forget();
            dispatch({ type: 'signedIn', token });
            return place;
        },
        [client],
    );

    const value = useMemo<AuthContextValue>(
        () => ({ state, signOut, beginOAuthSignIn, completeOAuthSignIn }),
        [state, signOut, beginOAuthSignIn, completeOAuthSignIn],
    );

    return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
};
