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


   # Timeout (seconds) for each readiness loop — prevents infinite hangs in CI
   let timeout_sec = 180

   print "▶ Creating mobile bucket..."
   mut attempts = 0
   loop {
       # sg.sh may already have created the bucket during container startup
       let existing = try {
           curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:8091/pools/default/buckets/mobile -u Administrator:password | into string
       } catch { "000" }
       if $existing == "200" { break }
       let status = try {
           ( curl -s -o /dev/null -w '%{http_code}' -X POST http://127.0.0.1:8091/pools/default/buckets -u Administrator:password
             -d name=mobile
             -d bucketType=couchbase
             -d ramQuotaMB=128
             -d flushEnabled=1 | into string )
       } catch { "000" }
       if $status == "202" or $status == "409" { break }
       $attempts = $attempts + 1
       if $attempts >= ($timeout_sec / 3) { error make {msg: $"Timed out waiting for mobile bucket creation \(last status: ($status)\)"} }
       print $"  ⏳ Waiting for bucket creation \(status: ($status)\)"
       sleep 3sec
   }
   print "✅ mobile bucket created"

   print "▶ Waiting for bucket to become ready..."
   $attempts = 0
   loop {
       let status = try {
           curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:8091/pools/default/buckets/mobile -u Administrator:password | into string
       } catch { "000" }
       if $status == "200" { break }
       $attempts = $attempts + 1
       if $attempts >= ($timeout_sec / 3) { error make {msg: $"Timed out waiting for mobile bucket to be ready \(last status: ($status)\)"} }
       print $"  ⏳ Bucket not ready yet \(status: ($status)\)"
       sleep 3sec
   }
   print "✅ mobile bucket is ready"

   # The 'mobile' SG database declares these collections; they must exist in the bucket first
   for c in [notes conversations] {
       curl -s -o /dev/null -X POST http://127.0.0.1:8091/pools/default/buckets/mobile/scopes/_default/collections -u Administrator:password -d $"name=($c)"
   }

   print "▶ Waiting for Sync Gateway ping..."
   $attempts = 0
   loop {
       let status = try {
           curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:4985/_ping -u Administrator:password | into string
       } catch { "000" }
       if $status == "200" { break }
       $attempts = $attempts + 1
       if $attempts >= ($timeout_sec / 3) { error make {msg: $"Timed out waiting for Sync Gateway to respond \(last status: ($status)\)"} }
       print $"  ⏳ Sync Gateway not responding \(status: ($status)\)"
       sleep 3sec
   }
   print "✅ Sync Gateway is responding"

   print "▶ Waiting for Sync Gateway bucket access..."
   $attempts = 0
   loop {
       let status = try {
           curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:4985/_all_dbs -u Administrator:password | into string
       } catch { "000" }
       if $status == "200" { break }
       $attempts = $attempts + 1
       if $attempts >= ($timeout_sec / 3) { error make {msg: $"Timed out waiting for Sync Gateway bucket access \(last status: ($status)\)"} }
       print $"  ⏳ Sync Gateway can't access bucket yet \(status: ($status)\)"
       sleep 3sec
   }
   print "✅ Sync Gateway bucket access OK"

   print "▶ Waiting for N1QL query service..."
   $attempts = 0
   loop {
       let result = try {
           curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:8093/query/service -u Administrator:password --data-urlencode 'statement=SELECT 1 FROM `mobile` LIMIT 1' | into string
       } catch { "000" }
       if $result == "200" { break }
       $attempts = $attempts + 1
       if $attempts >= ($timeout_sec / 3) { error make {msg: $"Timed out waiting for N1QL query service \(last status: ($result)\)"} }
       print $"  ⏳ N1QL query service not ready \(status: ($result)\)"
       sleep 3sec
   }
   print "✅ N1QL query service ready"

   print "▶ Waiting for SG admin API readiness..."
   $attempts = 0
   loop {
       let result = try {
           curl -s -o /dev/null -w '%{http_code}' -X PUT http://127.0.0.1:4985/readiness-probe-db/ -u Administrator:password -H 'Content-Type: application/json' -d '{"bucket":"mobile","num_index_replicas":0}' | into string
       } catch { "000" }
       if $result == "201" or $result == "412" or $result == "409" { break }
       $attempts = $attempts + 1
       if $attempts >= ($timeout_sec / 3) { error make {msg: $"Timed out waiting for SG admin API \(last status: ($result)\)"} }
       print $"  ⏳ SG admin API not ready \(status: ($result)\)"
       sleep 3sec
   }
   # Clean up the probe database
   curl -s -o /dev/null -X DELETE http://127.0.0.1:4985/readiness-probe-db/ -u Administrator:password

   # Create the shared 'mobile' SG database used by acceptance tests with proper collection declarations
   # Retried because newly created collections can take a few seconds to become visible to SG
   $attempts = 0
   loop {
       let result = try {
           curl -s -o /dev/null -w '%{http_code}' -X PUT http://127.0.0.1:4985/mobile/ -u Administrator:password -H 'Content-Type: application/json' -d '{
     "bucket": "mobile",
     "num_index_replicas": 0,
     "scopes": {
       "_default": {
         "collections": {
           "_default": {
             "sync": "function(doc, oldDoc) { if(doc.user_id) { channel(doc.user_id); requireUser(doc.user_id); requireAccess(doc.user_id); } }"
           },
           "notes": {},
           "conversations": {}
         }
       }
     },
     "import_docs": true,
     "enable_shared_bucket_access": true
   }' | into string
       } catch { "000" }
       if $result == "201" or $result == "412" { break }
       $attempts = $attempts + 1
       if $attempts >= ($timeout_sec / 3) { error make {msg: $"Timed out creating SG mobile database \(last status: ($result)\)"} }
       print $"  ⏳ SG mobile database not created yet \(status: ($result)\)"
       sleep 3sec
   }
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
