import type { Face } from '#kit/Animal.tsx';

/** The icon in `public/favicon.svg`, in parts, so that the lynx can close its eyes. */
export const lynx: Face = {
    name: 'Lynx',
    shape: (
        <path d="M7.2 3.4C7.9 5.3 8.7 6.5 9.8 7.4 11.2 8.2 12.3 9.2 13.1 10.4 15 10 17 10 18.9 10.4 19.7 9.2 20.8 8.2 22.2 7.4 23.3 6.5 24.1 5.3 24.8 3.4 25.5 7.4 25.4 11 24.5 14.2 26 17.4 27.2 20.8 27.8 24.8L22.2 23.4C20.6 25.8 18.6 27.2 16 27.8 13.4 27.2 11.4 25.8 9.8 23.4L4.2 24.8C4.8 20.8 6 17.4 7.5 14.2 6.6 11 6.5 7.4 7.2 3.4Z" />
    ),
    eyes: [
        [11.7, 18.4],
        [20.3, 18.4],
    ],
    eye: 1.35,
};
