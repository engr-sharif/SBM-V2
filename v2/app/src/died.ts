/** What a job is refused with when the worker itself gave out (a wasm trap:
 *  nearly always memory). Its own file, so a caller can know the words
 *  without loading the worker's code. */
export const WORKER_DIED = "That needed more memory than this device gave it.";
