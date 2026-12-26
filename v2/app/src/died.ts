/** What a job is refused with when the worker itself gave out (a wasm trap:
 *  nearly always memory). Its own file, so a caller can know the words
 *  without loading the worker's code. */
export const WORKER_DIED = "That needed more memory than this device gave it.";
/** What a job is refused with when the analyses cannot be started at all. */
export const NO_START = "The analyses could not be started";
/** Said to the jobs that went down with another's worker. */
export const RESTARTED = "The analyses were restarted: ask again.";
/** A refusal that is of the moment and not of what was asked: the same asked again may well be answered. */
export const passing = (e: unknown): boolean => (e as { name?: string })?.name === "LoadError" || (e instanceof Error && [WORKER_DIED, NO_START, RESTARTED].includes(e.message));
