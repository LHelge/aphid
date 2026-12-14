# The aphid documentation site (https://aphid.lhelge.se), served by aphid-server.
#
# Built and deployed to hoster by .github/workflows/docs.yml after aphid has
# rendered the site into docs/dist/. The docs run on the latest aphid-server
# release: on a release tag that is the image published just before, by the
# same workflow run. A site of your own should pin an exact version instead.
FROM ghcr.io/lhelge/aphid-server:latest
COPY dist /site
