import type { ShortenedUrl } from '../../types';
import { linksPage } from '../../sources';
import { NO_FILTERS } from './filters';

const download = (name: string, content: string): void => {
    const address = URL.createObjectURL(new Blob([content], { type: 'application/json' }));
    const anchor = document.createElement('a');
    anchor.href = address;
    anchor.download = name;
    // Works detached from document.
    anchor.click();
    // Else blob stays until page closes.
    URL.revokeObjectURL(address);
};

/** All of them, not what is on screen. */
export const exportLinks = async (): Promise<void> => {
    const links: ShortenedUrl[] = [];
    for (let next: string | null | undefined; next !== null; ) {
        const page = await linksPage(NO_FILTERS, next ?? null);
        links.push(...page.items);
        next = page.next;
    }
    const today = new Date().toISOString().slice(0, 10);
    download(`lynx-urls-export-${today}.json`, JSON.stringify(links, null, 2));
};
