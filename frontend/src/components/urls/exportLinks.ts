import { useCallback, useEffect, useRef, useState } from 'react';
import type { ShortenedUrl } from '../../types';
import { linksPage } from '../../sources';
import { extractErrorMessage } from '../../utils/errorHandling';
import { NO_FILTERS } from './filters';

/** Whole collection, not what is on screen. */
const collectAllLinks = async (signal: AbortSignal): Promise<readonly ShortenedUrl[]> => {
    const pages: ShortenedUrl[] = [];
    let cursor: string | null = null;

    do {
        const page = await linksPage(NO_FILTERS, cursor, signal);
        pages.push(...page.items);
        cursor = page.next;
    } while (cursor !== null && !signal.aborted);

    return pages;
};

const downloadJson = (filename: string, payload: unknown): void => {
    const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
    const objectUrl = URL.createObjectURL(blob);
    try {
        const anchor = document.createElement('a');
        anchor.href = objectUrl;
        anchor.download = filename;
        // Works detached from document.
        anchor.click();
    } finally {
        // Else blob stays until page closes.
        URL.revokeObjectURL(objectUrl);
    }
};

export interface LinkExport {
    readonly isExporting: boolean;
    readonly error: string | null;
    readonly exportJson: () => void;
}

export const useLinkExport = (): LinkExport => {
    const [isExporting, setIsExporting] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const controllerRef = useRef<AbortController | null>(null);

    useEffect(() => () => controllerRef.current?.abort(), []);

    const exportJson = useCallback(() => {
        if (controllerRef.current !== null) return; // one at a time
        const controller = new AbortController();
        controllerRef.current = controller;
        setIsExporting(true);
        setError(null);

        void collectAllLinks(controller.signal)
            .then((links) => {
                if (controller.signal.aborted) return;
                const today = new Date().toISOString().split('T')[0];
                downloadJson(`lynx-urls-export-${today}.json`, links);
            })
            .catch((cause: unknown) => {
                if (controller.signal.aborted) return;
                setError(extractErrorMessage(cause, 'Lynx could not export your links. Try again.'));
            })
            .finally(() => {
                controllerRef.current = null;
                if (!controller.signal.aborted) setIsExporting(false);
            });
    }, []);

    return { isExporting, error, exportJson };
};
