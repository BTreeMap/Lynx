import { useEffect, useMemo, useRef, useState } from 'react';
import { Navigate, useNavigate, useSearchParams } from 'react-router-dom';
import { Button } from '#kit/Button.tsx';
import { Gate } from '#kit/Gate.tsx';
import { Note } from '#kit/Note.tsx';
import { authMode } from '../auth/model';
import { lynx } from '../face';
import { useAuth } from '../hooks/useAuth';
import { assertNever } from '../lib/assertNever';

/** Exactly one of three, so exchange never checks for missing code again. */
type CallbackParams =
    | { readonly tag: 'granted'; readonly code: string; readonly state: string }
    | { readonly tag: 'denied'; readonly message: string }
    | { readonly tag: 'malformed' };

const parseCallbackParams = (params: URLSearchParams): CallbackParams => {
    const providerError = params.get('error');
    if (providerError) {
        return { tag: 'denied', message: params.get('error_description') || providerError };
    }

    const code = params.get('code');
    const state = params.get('state');
    return code && state ? { tag: 'granted', code, state } : { tag: 'malformed' };
};

type ExchangePhase =
    | { readonly tag: 'exchanging' }
    | { readonly tag: 'failed'; readonly message: string };

export const OAuthCallback = () => {
    const [searchParams] = useSearchParams();
    const navigate = useNavigate();
    const { state: auth, completeOAuthSignIn } = useAuth();
    const [phase, setPhase] = useState<ExchangePhase>({ tag: 'exchanging' });

    const callback = useMemo(() => parseCallbackParams(searchParams), [searchParams]);

    /* Code works once, but React runs effects twice in development. */
    const attempted = useRef<string | null>(null);

    useEffect(() => {
        if (callback.tag !== 'granted') return;
        const attemptKey = `${callback.code}:${callback.state}`;
        if (attempted.current === attemptKey) return;
        attempted.current = attemptKey;

        let cancelled = false;
        completeOAuthSignIn(callback.code, callback.state).then(
            () => {
                if (!cancelled) navigate('/', { replace: true });
            },
            (error: unknown) => {
                if (cancelled) return;
                setPhase({
                    tag: 'failed',
                    message:
                        error instanceof Error ? error.message : 'The sign-in did not finish. Try again.',
                });
            },
        );
        return () => {
            cancelled = true;
        };
    }, [callback, completeOAuthSignIn, navigate]);

    if (authMode(auth) !== 'oauth') {
        return <Navigate to="/" replace />;
    }

    const failure = ((): string | null => {
        switch (callback.tag) {
            case 'denied':
                return callback.message;
            case 'malformed':
                return 'The identity provider sent back an incomplete answer. Sign in again.';
            case 'granted':
                return phase.tag === 'failed' ? phase.message : null;
            default:
                return assertNever(callback);
        }
    })();

    return (
        <Gate face={lynx}>
            <Button kind="main" busy={failure === null} onClick={() => navigate('/', { replace: true })}>
                {failure === null ? 'Signing in' : 'Try again'}
            </Button>
            {failure !== null && <Note>{failure}</Note>}
        </Gate>
    );
};
