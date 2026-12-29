# Download page

The page at [tamra.rajendrakhope.com](https://tamra.rajendrakhope.com): plain HTML, CSS and JavaScript in `public/`, served by nginx. The look follows the ThingsVU brand kit.

The links follow the newest GitHub release by themselves. If GitHub does not answer, the page uses the version written in `public/index.html`. Parts marked `data-until="0.2.0"` disappear once that version is released.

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
