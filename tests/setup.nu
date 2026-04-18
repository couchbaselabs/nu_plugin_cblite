def couchbase_sbx_build_image [] {
    docker build -t cbm/sandbox -f ../Sandbox_Dockerfile ..
}

def couchbase_sbx_start [] {
 if ( couchbase_sbx_image_exist ) {
    couchbase_sbx_run
  } else {
    couchbase_sbx_build_image
    couchbase_sbx_run
  }
}

def couchbase_sbx_run [] {
   ( docker run --name sbx
    -d
    --rm
    -p 8091-8094:8091-8094
    -p 11210:11210
    -p 4984-4986:4984-4986
     cbm/sandbox couchbase-server )


   print "▶ Creating mobile bucket..."
   loop {
       let status = try {
           curl -s -o /dev/null -w '%{http_code}' -X POST http://127.0.0.1:8091/pools/default/buckets -u Administrator:password \
             -d name=mobile \
             -d bucketType=couchbase \
             -d ramQuotaMB=128 \
             -d flushEnabled=1 | into string
       } catch { "000" }
       if $status == "202" or $status == "409" { break }
       print $"  ⏳ Waiting for bucket creation \(status: ($status)\)"
       sleep 3sec
   }
   print "✅ mobile bucket created"

   print "▶ Waiting for bucket to become ready..."
   loop {
       let status = try {
           curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:8091/pools/default/buckets/mobile -u Administrator:password | into string
       } catch { "000" }
       if $status == "200" { break }
       print $"  ⏳ Bucket not ready yet \(status: ($status)\)"
       sleep 3sec
   }
   print "✅ mobile bucket is ready"

   print "▶ Waiting for Sync Gateway ping..."
   loop {
       let status = try {
           curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:4985/_ping -u Administrator:password | into string
       } catch { "000" }
       if $status == "200" { break }
       print $"  ⏳ Sync Gateway not responding \(status: ($status)\)"
       sleep 3sec
   }
   print "✅ Sync Gateway is responding"

   print "▶ Waiting for Sync Gateway bucket access..."
   loop {
       let status = try {
           curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:4985/_all_dbs -u Administrator:password | into string
       } catch { "000" }
       if $status == "200" { break }
       print $"  ⏳ Sync Gateway can't access bucket yet \(status: ($status)\)"
       sleep 3sec
   }
   print "✅ Sync Gateway bucket access OK"

   print "▶ Waiting for N1QL query service..."
   loop {
       let result = try {
           curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:8093/query/service -u Administrator:password --data-urlencode 'statement=SELECT 1 FROM `mobile` LIMIT 1' | into string
       } catch { "000" }
       if $result == "200" { break }
       print $"  ⏳ N1QL query service not ready \(status: ($result)\)"
       sleep 3sec
   }
   print "✅ N1QL query service ready"

   print "▶ Waiting for SG admin API readiness..."
   loop {
       let result = try {
           curl -s -o /dev/null -w '%{http_code}' -X PUT http://127.0.0.1:4985/readiness-probe-db/ -u Administrator:password -H 'Content-Type: application/json' -d '{"bucket":"mobile","num_index_replicas":0}' | into string
       } catch { "000" }
       if $result == "201" or $result == "412" or $result == "409" { break }
       print $"  ⏳ SG admin API not ready \(status: ($result)\)"
       sleep 3sec
   }
   # Clean up the probe database
   curl -s -o /dev/null -X DELETE http://127.0.0.1:4985/readiness-probe-db/ -u Administrator:password

   # Create the shared 'mobile' SG database used by acceptance tests with proper collection declarations
   curl -s -o /dev/null -X PUT http://127.0.0.1:4985/mobile/ -u Administrator:password -H 'Content-Type: application/json' -d '{
     "bucket": "mobile",
     "num_index_replicas": 0,
     "scopes": {
       "_default": {
         "collections": {
           "_default": {},
           "notes": {},
           "conversations": {}
         }
       }
     },
     "sync": "function(doc, oldDoc) { if(doc.user_id) { channel(doc.user_id); requireUser(doc.user_id); requireAccess(doc.user_id); } }",
     "import_docs": true,
     "enable_shared_bucket_access": true
   }'
   # Create a replication user on the public port (admin credentials don't work on port 4984)
   curl -s -o /dev/null -X PUT http://127.0.0.1:4985/mobile/_user/testuser -u Administrator:password -H 'Content-Type: application/json' -d '{"password":"testpass","admin_channels":["*"]}'
}

def couchbase_sbx_stop [] {
    docker stop sbx
}

def couchbase_sbx_is_running [] {
    docker ps --format json | lines | each { from json } | get --optional Names | where { |x| $x | is-not-empty } | where { |x| "sbx" in $x } | is-not-empty
}

def couchbase_sbx_image_exist [] {
 docker images --format '{{.Repository}}:{{.Tag}}' | lines | where { |x| $x == "cbm/sandbox:latest" } | is-not-empty
}
