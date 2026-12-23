import { useState } from 'react';
import { Button } from '#kit/Button.tsx';
import { Gate } from '#kit/Gate.tsx';
import { Note } from '#kit/Note.tsx';
import { authMode } from '../auth/model';
import { lynx } from '../face';
import { useAuth } from '../hooks/useAuth';

/** A sign-in that starts ends in leaving this page, or in a failure. */
type SignInPhase =
    | { readonly tag: 'idle' }
    | { readonly tag: 'starting' }
    | { readonly tag: 'failed'; readonly message: string };

export const Login = () => {
    const { state, beginOAuthSignIn } = useAuth();
    const [phase, setPhase] = useState<SignInPhase>({ tag: 'idle' });

    if (authMode(state) === 'unknown') {
        return (
            <Gate face={lynx}>
                <Button kind="main" onClick={() => window.location.reload()}>
                    Try again
                </Button>
                <Note>Lynx did not answer.</Note>
            </Gate>
        );
    }

    const start = () => {
        setPhase({ tag: 'starting' });
        beginOAuthSignIn().catch((cause: unknown) => {
            const message = cause instanceof Error ? cause.message : 'The sign-in did not start. Try again.';
            setPhase({ tag: 'failed', message });
        });
    };
    return (
        <Gate face={lynx}>
            <Button kind="main" busy={phase.tag === 'starting'} onClick={start}>
                Sign in
            </Button>
            {phase.tag === 'failed' && <Note>{phase.message}</Note>}
        </Gate>
    );
};
