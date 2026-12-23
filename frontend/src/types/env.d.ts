/** Else any `VITE_*` name compiles. Both may be unset. */
interface ImportMetaEnv {
    /** Default `/api`. */
    readonly VITE_API_URL?: string;
    /** Used when link has no `redirect_base_url`. */
    readonly VITE_REDIRECT_URL?: string;
}
