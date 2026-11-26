//! Application services.
//!
//! This module is intentionally empty. The previous `NoteService`,
//! `SearchService` and `VaultService` types were never constructed by the
//! application — `NexusApp` talks to the storage layer directly and the
//! background `SaveWorker` owns note writes. Keeping unimplemented service
//! shells only suggested a layer that did not exist.
