# A few short documents about Couchbase Lite, used as the knowledge base of the examples.
export def documents [] : nothing -> list<record<id: string, text: string>> {
    [
        {id: "sync", text: "Replication synchronizes a database with another peer or with Sync Gateway, pushing and pulling changes."}
        {id: "conflicts", text: "A conflict happens when a document changed on both sides; a resolver decides which revision to keep."}
        {id: "vectors", text: "A vector index stores embeddings so that you can search for the nearest neighbours of a query vector."}
        {id: "encryption", text: "A database can be encrypted with a key, and sensitive properties can be encrypted during replication."}
        {id: "p2p", text: "A listener lets peers replicate directly with each other over a WebSocket, secured with TLS."}
        {id: "blobs", text: "Blobs store binary content such as images next to the documents that refer to them."}
        {id: "queries", text: "Queries are written in N1QL and run locally, with indexes to make them fast."}
    ]
}
