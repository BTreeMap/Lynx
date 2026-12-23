import { useCallback, useEffect, useRef, useState } from 'react';
import type { ShortenedUrl } from '../../types';
import { extractErrorMessage } from '../../utils/errorHandling';
import { NO_FILTERS } from './filters';
import { fetchLinkPage } from './useLinkCollection';

/**
 * Export every link the caller can see as JSON.
 *
 * An export is of the whole collection, not of the current search or of however far the
 * user happened to have paged.
 */
const collectAllLinks = async (signal: AbortSignal): Promise<readonly ShortenedUrl[]> => {
    const pages: ShortenedUrl[] = [];
    let cursor: string | null = null;

    do {
        const page = await fetchLinkPage(NO_FILTERS, cursor, signal);
        pages.push(...page.items);
        cursor = page.nextCursor;
    } while (cursor !== null && !signal.aborted);

    return pages;
};

/** Hand a blob to the browser's download machinery and release it again. */
const downloadJson = (filename: string, payload: unknown): void => {
    const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
    const objectUrl = URL.createObjectURL(blob);
    try {
        const anchor = document.createElement('a');
        anchor.href = objectUrl;
        anchor.download = filename;
        // No need to attach it to the document: a detached anchor's `click()` starts the
        // download in every browser this app targets.
        anchor.click();
    } finally {
        // Paired with `createObjectURL` unconditionally — an exception between the two
        // would otherwise leak the blob for the lifetime of the document.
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
        if (controllerRef.current !== null) return; // one export at a time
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
