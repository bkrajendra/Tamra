# Download page

The page at [tamra.rajendrakhope.com](https://tamra.rajendrakhope.com): plain HTML, CSS and JavaScript in `public/`, served by nginx. Its colours are Tamra's own copper, from the logo and the app.

A new Tamra release needs no change here. The version, sizes and links come from the newest GitHub release, in the visitor's browser. If GitHub does not answer, the links lead to the page of the newest release.

Visits are counted with Google Analytics, through the Tag Manager container `GTM-NS76ZGZJ`. The security policy in `nginx.conf` lets it load Google's own tags only: a "Custom HTML" tag, or a tag of another company, needs a change there.

## Look at it

```sh
docker build -t tamra-site site
docker run --rm --read-only --tmpfs /tmp -p 8080:8080 tamra-site
```

## Publish a change

1. Raise the version in `k8s/tamra-site-app.yaml`, in the label and in the image tag. The "Site" workflow builds the image and pushes it to ghcr.io under that tag, also from a pull request. It never overwrites a tag that exists.
2. Apply it:

   ```sh
   kubectl --context=mykube apply -f site/k8s/
   kubectl --context=mykube -n rajendra rollout status deployment/tamra-site
   ```

To go back: `kubectl --context=mykube -n rajendra rollout undo deployment/tamra-site`.
