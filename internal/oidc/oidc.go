// Package oidc implements trusted publishing: a CI job exchanges the OIDC ID
// token of its CI provider for a short-lived Coolify API token, so no
// long-lived API token has to be stored as a CI secret.
package oidc

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"
)

const (
	// IDTokenEnv holds a ready OIDC ID token, for example one that GitLab CI
	// creates with `id_tokens:`.
	IDTokenEnv = "COOLIFY_ID_TOKEN"
	// AudienceEnv overrides the audience requested from GitHub Actions.
	AudienceEnv = "COOLIFY_OIDC_AUDIENCE"

	gitHubRequestURLEnv   = "ACTIONS_ID_TOKEN_REQUEST_URL"
	gitHubRequestTokenEnv = "ACTIONS_ID_TOKEN_REQUEST_TOKEN"
	exchangePath          = "/api/v1/auth/oidc/token"
	requestTimeout        = 30 * time.Second
	maxResponseBytes      = 1 << 20

	publisherHint = "check the subject, extra claims, and audience of the trusted publisher in Coolify → Security → API Tokens → Trusted publishers"
)

// ErrNoSource means that no CI OIDC source is available in the environment.
var ErrNoSource = errors.New("no CI OIDC source found")

// Getenv looks up an environment variable, like os.Getenv.
type Getenv func(string) string

// AccessToken gets an ID token from the CI environment and exchanges it at
// the Coolify instance for a short-lived API token. It returns ErrNoSource
// when the environment has no ID token.
func AccessToken(ctx context.Context, getenv Getenv, instanceURL string) (string, error) {
	audience, err := Audience(getenv, instanceURL)
	if err != nil {
		return "", err
	}
	client := &http.Client{
		Timeout: requestTimeout,
		// Never follow a redirect: it could carry the ID token to another host.
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
	}
	idToken, err := IDToken(ctx, getenv, client, audience)
	if err != nil {
		return "", err
	}
	return Exchange(ctx, client, instanceURL, idToken, audience)
}

// Audience returns the audience to request: the value of AudienceEnv, or the
// origin (scheme, host, and port) of the instance URL.
func Audience(getenv Getenv, instanceURL string) (string, error) {
	if audience := strings.TrimSpace(getenv(AudienceEnv)); audience != "" {
		return audience, nil
	}
	u, err := url.Parse(instanceURL)
	if err != nil || u.Scheme == "" || u.Host == "" {
		return "", fmt.Errorf("invalid instance URL %q", instanceURL)
	}
	return u.Scheme + "://" + u.Host, nil
}

// IDToken returns the OIDC ID token of the first available source:
// IDTokenEnv, then GitHub Actions.
func IDToken(ctx context.Context, getenv Getenv, client *http.Client, audience string) (string, error) {
	if token := strings.TrimSpace(getenv(IDTokenEnv)); token != "" {
		return token, nil
	}
	requestURL := getenv(gitHubRequestURLEnv)
	requestToken := getenv(gitHubRequestTokenEnv)
	if requestURL != "" && requestToken != "" {
		return gitHubIDToken(ctx, client, requestURL, requestToken, audience)
	}
	if getenv("GITHUB_ACTIONS") == "true" {
		return "", errors.New("no API token is configured and GitHub Actions did not provide an OIDC token; add `permissions: id-token: write` to the workflow or job to use trusted publishing")
	}
	return "", ErrNoSource
}

func gitHubIDToken(ctx context.Context, client *http.Client, requestURL, requestToken, audience string) (string, error) {
	u, err := url.Parse(requestURL)
	if err != nil {
		return "", fmt.Errorf("invalid %s: %w", gitHubRequestURLEnv, err)
	}
	query := u.Query()
	query.Set("audience", audience)
	u.RawQuery = query.Encode()

	req, err := http.NewRequestWithContext(ctx, http.MethodGet, u.String(), nil)
	if err != nil {
		return "", fmt.Errorf("failed to create GitHub OIDC request: %w", err)
	}
	req.Header.Set("Authorization", "bearer "+requestToken)
	req.Header.Set("Accept", "application/json")

	body, status, err := send(client, req)
	if err != nil {
		return "", fmt.Errorf("failed to get an OIDC token from GitHub Actions: %w", err)
	}
	if status != http.StatusOK {
		return "", fmt.Errorf("failed to get an OIDC token from GitHub Actions: HTTP %d", status)
	}
	var resp struct {
		Value string `json:"value"`
	}
	if err := json.Unmarshal(body, &resp); err != nil || resp.Value == "" {
		return "", errors.New("failed to get an OIDC token from GitHub Actions: the response has no token")
	}
	return resp.Value, nil
}

// Exchange trades an ID token for a short-lived API token at the instance.
// The audience is only used in error messages.
func Exchange(ctx context.Context, client *http.Client, instanceURL, idToken, audience string) (string, error) {
	payload, err := json.Marshal(map[string]string{"token": idToken})
	if err != nil {
		return "", fmt.Errorf("failed to encode the token exchange request: %w", err)
	}
	endpoint := strings.TrimRight(instanceURL, "/") + exchangePath
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, endpoint, bytes.NewReader(payload))
	if err != nil {
		return "", fmt.Errorf("failed to create the token exchange request: %w", err)
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Accept", "application/json")

	body, status, err := send(client, req)
	if err != nil {
		return "", fmt.Errorf("trusted publishing token exchange failed: %w", err)
	}

	var resp struct {
		AccessToken string `json:"access_token"`
		Message     string `json:"message"`
	}
	_ = json.Unmarshal(body, &resp)

	switch {
	case status == http.StatusOK && resp.AccessToken != "":
		return resp.AccessToken, nil
	case status == http.StatusOK:
		return "", errors.New("trusted publishing token exchange failed: the response has no access token")
	case status == http.StatusUnauthorized:
		return "", fmt.Errorf("trusted publishing token exchange failed: %s\nHint: %s (audience: %s)", messageOr(resp.Message, "the ID token was rejected"), publisherHint, audience)
	case status == http.StatusNotFound:
		return "", errors.New("trusted publishing token exchange failed: this Coolify instance does not support trusted publishing (HTTP 404); upgrade Coolify or configure an API token")
	default:
		return "", fmt.Errorf("trusted publishing token exchange failed: HTTP %d: %s", status, messageOr(resp.Message, http.StatusText(status)))
	}
}

func send(client *http.Client, req *http.Request) ([]byte, int, error) {
	resp, err := client.Do(req) //nolint:gosec // G704: URL is the CI token service or the user-configured Coolify instance
	if err != nil {
		return nil, 0, err
	}
	defer resp.Body.Close()
	body, err := io.ReadAll(io.LimitReader(resp.Body, maxResponseBytes))
	if err != nil {
		return nil, 0, fmt.Errorf("failed to read response: %w", err)
	}
	return body, resp.StatusCode, nil
}

func messageOr(message, fallback string) string {
	if message != "" {
		return message
	}
	return fallback
}
