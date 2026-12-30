// Generate a synthetic HTTP failure for OpenTelemetry auto-instrumentation.
const http = require('node:http');

const server = http.createServer((_request, response) => {
  response.writeHead(500).end();
});

server.listen(0, '127.0.0.1', () => {
  const request = http.get(`http://127.0.0.1:${server.address().port}/demo`, response => {
    response.resume();
    response.on('end', () => {
      if (response.statusCode !== 500) process.exitCode = 1;
      server.close();
    });
  });
  request.setTimeout(5000, () => request.destroy(new Error('Demo request timed out')));
  request.on('error', error => {
    console.error(error.message);
    process.exitCode = 1;
    server.close();
  });
});
